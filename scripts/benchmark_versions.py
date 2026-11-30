#!/usr/bin/env python3
"""Compare Rust/GTK apps or two native builds on a running niri session.

Requires Python 3 + psutil, niri IPC, an already-built release binary, and the
legacy GTK dependencies unless --baseline-binary is used. Uses temporary
HOME/config/cache directories and an HTTP server bound to loopback; never reads
the user's app configuration.
Results are written outside the repository unless --output is specified.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import http.server
import json
import math
import os
import platform
import random
import signal
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import psutil

REPO = Path(__file__).resolve().parents[1]
SOURCE = "Explain how an event loop processes asynchronous tasks."
MODEL = "benchmark-local-model"
CACHED = "事件循环按队列处理异步任务，在等待 I/O 时继续执行其他已就绪任务。" * 8
BLOCK = """## 事件循环与异步任务\n\n事件循环通过 **任务队列** 协调工作；等待网络响应时，其他任务可以继续执行。\n\n- 使用异步 I/O 避免阻塞界面。\n- 保留取消能力和错误处理。\n- 在流式输出时保持用户阅读位置。\n\n```rust\nasync fn example() {\n    let response = fetch().await;\n    println!(\"{response}\");\n}\n```\n\n"""
MARKDOWN = "# 本地性能测试\n\n" + BLOCK * 12


class Windows:
    def __init__(self):
        self.cv = threading.Condition()
        self.mapped = {}
        self.ready = threading.Event()
        self.proc = subprocess.Popen(
            ["niri", "msg", "-j", "event-stream"],
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            bufsize=1,
        )
        threading.Thread(target=self.read, daemon=True).start()
        if not self.ready.wait(5):
            self.close()
            raise RuntimeError("niri event stream did not initialize")

    def read(self):
        for line in self.proc.stdout:
            timestamp = time.perf_counter()
            event = json.loads(line)
            self.ready.set()
            if "WindowOpenedOrChanged" in event:
                window = event["WindowOpenedOrChanged"]["window"]
                if window.get("pid"):
                    with self.cv:
                        self.mapped.setdefault(window["pid"], (timestamp, window))
                        self.cv.notify_all()

    def wait(self, proc, timeout=15):
        deadline = time.perf_counter() + timeout
        with self.cv:
            while proc.pid not in self.mapped:
                if proc.poll() is not None:
                    raise RuntimeError(f"app exited before mapping: {proc.returncode}")
                remaining = deadline - time.perf_counter()
                if remaining <= 0:
                    raise TimeoutError("app did not map a window")
                self.cv.wait(min(remaining, 0.1))
            return self.mapped.pop(proc.pid)

    def close(self):
        self.proc.terminate()
        self.proc.wait(timeout=5)


def action(name, window_id, *args):
    subprocess.run(
        ["niri", "msg", "action", name, "--id", str(window_id), *args],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=True,
    )


def memory(proc):
    """Sample app plus any currently living descendants; PSS avoids double count."""
    values = {
        "rss_mib": 0.0,
        "pss_mib": 0.0,
        "uss_mib": 0.0,
        "threads": 0,
        "processes": 0,
    }
    for child in [proc, *proc.children(recursive=True)]:
        try:
            mem = child.memory_full_info()
            values["rss_mib"] += mem.rss / 2**20
            values["pss_mib"] += mem.pss / 2**20
            values["uss_mib"] += mem.uss / 2**20
            values["threads"] += child.num_threads()
            values["processes"] += 1
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    return values


def cpu(proc):
    total = 0.0
    for child in [proc, *proc.children(recursive=True)]:
        try:
            times = child.cpu_times()
            total += times.user + times.system
        except psutil.NoSuchProcess:
            pass
    return total


def gpu_memory(pid):
    clients = {}
    for path in Path(f"/proc/{pid}/fdinfo").glob("*"):
        try:
            data = dict(
                line.split(":", 1)
                for line in path.read_text().splitlines()
                if ":" in line
            )
        except (OSError, ValueError):
            continue
        if "drm-driver" not in data:
            continue
        key = (
            data.get("drm-pdev", "").strip(),
            data.get("drm-client-id", path.name).strip(),
        )
        clients[key] = {k: v.strip() for k, v in data.items() if k.startswith("drm-")}
    return list(clients.values())


def seed_cache(directory):
    with sqlite3.connect(directory / "history.db") as db:
        db.execute("PRAGMA journal_mode=WAL")
        db.executescript("""
            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT, cache_key TEXT,
                source TEXT NOT NULL, translation TEXT NOT NULL,
                model TEXT NOT NULL DEFAULT '', prompt_version TEXT NOT NULL DEFAULT 'legacy',
                created_at REAL NOT NULL, last_used REAL NOT NULL);
            CREATE UNIQUE INDEX IF NOT EXISTS idx_cache_key ON history(cache_key);
            CREATE INDEX IF NOT EXISTS idx_source ON history(source);
            CREATE INDEX IF NOT EXISTS idx_last_used ON history(last_used);
            DELETE FROM history;
        """)
        key = hashlib.sha256(f"translate:v2\0{MODEL}\0{SOURCE}".encode()).hexdigest()
        now = time.time()
        db.execute(
            "INSERT INTO history(cache_key,source,translation,model,prompt_version,created_at,last_used) VALUES(?,?,?,?,?,?,?)",
            (key, SOURCE, CACHED, MODEL, "translate:v2", now, now),
        )


def wait_until(deadline):
    time.sleep(max(0.0, deadline - time.perf_counter()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary", type=Path, default=REPO / "target/release/pop-translate"
    )
    parser.add_argument("--python", default=sys.executable)
    parser.add_argument(
        "--log-level",
        default="error",
        help="app logging filter; pop_translate=debug includes startup phase timings",
    )
    parser.add_argument(
        "--baseline-binary",
        type=Path,
        help="compare an earlier native binary instead of the legacy Python app",
    )
    parser.add_argument(
        "--restore-focus",
        action="store_true",
        help="restore the original window focus after each mapping, for both versions",
    )
    parser.add_argument(
        "--memory-maps",
        action="store_true",
        help="record grouped /proc memory mappings after the idle measurements",
    )
    parser.add_argument(
        "--scenarios",
        nargs="+",
        choices=("chat_idle", "cached_translate", "markdown_stream", "vision_stream"),
        default=("chat_idle", "cached_translate", "markdown_stream"),
    )
    parser.add_argument(
        "--vision-fixture", type=Path, help="PNG to feed to Rust --vision"
    )
    parser.add_argument(
        "--max-rss-mb", type=float, help="strict Rust process peak in decimal MB"
    )
    parser.add_argument("--rounds", type=int, default=15)
    parser.add_argument("--stream-rounds", type=int, default=5)
    parser.add_argument("--idle-seconds", type=float, default=3.0)
    parser.add_argument("--settle-seconds", type=float, default=1.0)
    parser.add_argument("--chunk-chars", type=int, default=16)
    parser.add_argument("--chunk-interval", type=float, default=0.03)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if not args.binary.is_file():
        parser.error("build the release binary first: cargo build --release --locked")
    if args.baseline_binary is not None and not args.baseline_binary.is_file():
        parser.error("baseline binary does not exist")
    if "vision_stream" in args.scenarios and (
        args.baseline_binary is None
        or not args.vision_fixture
        or not args.vision_fixture.is_file()
    ):
        parser.error(
            "vision_stream requires --baseline-binary and an existing --vision-fixture"
        )
    if args.max_rss_mb is not None and args.max_rss_mb <= 0:
        parser.error("--max-rss-mb must be positive")
    baseline_version = "baseline" if args.baseline_binary is not None else "python"
    if (
        min(args.rounds, args.stream_rounds) < 1
        or args.idle_seconds <= 0
        or args.settle_seconds < 0
        or args.chunk_chars < 1
        or args.chunk_interval < 0
    ):
        parser.error(
            "rounds, idle-seconds and chunk-chars must be positive; intervals must be nonnegative"
        )
    root = args.output or Path(tempfile.mkdtemp(prefix="pop-translate-benchmark-"))
    root.mkdir(parents=True, exist_ok=True)
    root = root.resolve()
    home = root / "home"
    config_dir = home / ".config/pop-translate"
    config_dir.mkdir(parents=True, exist_ok=True)
    home.chmod(0o700)
    fixture_hash = None
    if "vision_stream" in args.scenarios:
        fixture_hash = hashlib.sha256(args.vision_fixture.read_bytes()).digest()
        fake_bin = root / "capture-fixture-bin"
        fake_bin.mkdir(exist_ok=True)
        for name, command in {
            "slurp": "echo '0,0 1x1'",
            "grim": 'exec cp -- "$BENCHMARK_VISION_FIXTURE" "$3"',
        }.items():
            program = fake_bin / name
            program.write_text(f"#!/bin/sh\n{command}\n")
            program.chmod(0o700)
    lock = threading.Lock()
    requests = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            started = time.perf_counter()
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            item = {
                "started": started,
                "done": None,
                "release": threading.Event(),
                "messages": len(body.get("messages", [])),
            }
            for message in body.get("messages", []):
                content = message.get("content")
                if isinstance(content, list):
                    for part in content:
                        if part.get("type") == "image_url":
                            url = part["image_url"]["url"]
                            prefix = "data:image/png;base64,"
                            if url.startswith(prefix):
                                data = base64.b64decode(
                                    url[len(prefix) :], validate=True
                                )
                                item["image_verified"] = (
                                    hashlib.sha256(data).digest() == fixture_hash
                                )
            with lock:
                requests.append(item)
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Connection", "close")
            self.end_headers()
            try:
                if not item["release"].wait(15):
                    raise RuntimeError("benchmark did not release stream")
                item["stream_started"] = time.perf_counter()
                for i in range(0, len(MARKDOWN), args.chunk_chars):
                    packet = {
                        "choices": [
                            {"delta": {"content": MARKDOWN[i : i + args.chunk_chars]}}
                        ]
                    }
                    self.wfile.write(
                        (
                            "data: " + json.dumps(packet, ensure_ascii=False) + "\n\n"
                        ).encode()
                    )
                    self.wfile.flush()
                    wait_until(
                        item["stream_started"]
                        + (i // args.chunk_chars + 1) * args.chunk_interval
                    )
                self.wfile.write(
                    b'data: {"choices":[],"usage":{"completion_tokens":1200}}\n\ndata: [DONE]\n\n'
                )
                self.wfile.flush()
                item["done"] = time.perf_counter()
            except (BrokenPipeError, ConnectionResetError):
                item["error"] = "client closed connection"

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    config = {
        "api_key": "benchmark-local-placeholder",
        "api_url": f"http://127.0.0.1:{server.server_port}/chat/completions",
        "model": MODEL,
        "vision_model": MODEL,
        "timeout": 60,
    }
    (config_dir / "config.json").write_text(json.dumps(config))
    (config_dir / "config.json").chmod(0o600)
    env = {k: v for k, v in os.environ.items() if not k.startswith("POP_TRANSLATE_")}
    env.update(
        HOME=str(home),
        XDG_CONFIG_HOME=str(home / ".config"),
        XDG_CACHE_HOME=str(home / ".cache"),
        XDG_DATA_HOME=str(home / ".local/share"),
        PYTHONPATH=str(REPO),
        POP_TRANSLATE_LOG_LEVEL=args.log_level,
        NO_PROXY="127.0.0.1,localhost",
        no_proxy="127.0.0.1,localhost",
    )
    # No inherited proxy should affect the loopback-only workload.
    for key in (
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ):
        env.pop(key, None)
    windows = Windows()
    active = None
    results = []
    original_focus = json.loads(
        subprocess.check_output(["niri", "msg", "-j", "focused-window"])
    )

    def run(version, scenario, number, warmup=False):
        nonlocal active
        seed_cache(config_dir)
        tab = {
            "chat_idle": "chat",
            "cached_translate": "translate",
            "markdown_stream": "explain",
            "vision_stream": "vision",
        }[scenario]
        streaming = scenario in ("markdown_stream", "vision_stream")
        if version == "rust":
            cmd = [str(args.binary.resolve())]
        elif args.baseline_binary is not None:
            cmd = [str(args.baseline_binary.resolve())]
        else:
            cmd = [args.python, "-m", "pop_translate"]
        launch_env = env
        if scenario == "vision_stream":
            cmd += ["--vision"]
            launch_env = dict(
                env,
                PATH=f"{fake_bin}{os.pathsep}{env['PATH']}",
                BENCHMARK_VISION_FIXTURE=str(args.vision_fixture.resolve()),
            )
        else:
            cmd += ["--text", SOURCE, "--tab", tab]
        prefix = f"{'warmup-' if warmup else ''}{scenario}-{number:02d}-{version}"
        with (root / f"{prefix}.log").open("w") as log:
            with lock:
                request_index = len(requests)
            started = time.perf_counter()
            active = subprocess.Popen(
                cmd,
                cwd=REPO,
                env=launch_env,
                stdout=log,
                stderr=log,
                start_new_session=True,
            )
            proc = psutil.Process(active.pid)
            try:
                mapped_at, window = windows.wait(active)
                if args.restore_focus and original_focus:
                    action("focus-window", original_focus["id"])
                result = {
                    "version": version,
                    "scenario": scenario,
                    "round": number,
                    "map_ms": (mapped_at - started) * 1000,
                    "pid": active.pid,
                    "window_at_map": window.get("layout", {}).get("window_size"),
                }
                # Standardize resource samples to the same logical size after mapping.
                action("set-window-width", window["id"], "680")
                action("set-window-height", window["id"], "600")
                if args.restore_focus and original_focus:
                    # Mounting can issue a focus request after the first mapping
                    # event. Restore again after that initial frame settles.
                    wait_until(mapped_at + 0.1)
                    action("focus-window", original_focus["id"])
                if streaming:
                    deadline = time.perf_counter() + 15
                    while time.perf_counter() < deadline:
                        with lock:
                            current = requests[request_index:]
                        if current:
                            break
                        if active.poll() is not None:
                            raise RuntimeError("app exited before HTTP request")
                        time.sleep(0.005)
                    if not current:
                        raise TimeoutError("no loopback request")
                    request = current[0]
                    result["request_ms"] = (request["started"] - started) * 1000
                    tick_start, cpu_start = time.perf_counter(), cpu(proc)
                    peaks = []
                    request["release"].set()
                    while request["done"] is None and time.perf_counter() < deadline:
                        peaks.append(memory(proc))
                        time.sleep(0.05)
                    if request["done"] is None:
                        raise TimeoutError("stream did not complete")
                    # Include the client's final parse/render tail in the active phase.
                    while time.perf_counter() < request["done"] + 0.5:
                        peaks.append(memory(proc))
                        time.sleep(0.05)
                    elapsed = time.perf_counter() - tick_start
                    result.update(
                        stream_cpu_ms=(cpu(proc) - cpu_start) * 1000,
                        stream_observed_s=elapsed,
                    )
                    result["stream_cpu_pct"] = result["stream_cpu_ms"] / (elapsed * 10)
                    result["observed_stream_peak_rss_mib"] = max(
                        m["rss_mib"] for m in peaks
                    )
                    result["observed_stream_peak_pss_mib"] = max(
                        m["pss_mib"] for m in peaks
                    )
                    result["server_stream_ms"] = (
                        request["done"] - request["stream_started"]
                    ) * 1000
                else:
                    wait_until(mapped_at + args.settle_seconds)
                before = memory(proc)
                tick_start, cpu_start = time.perf_counter(), cpu(proc)
                samples = [before]
                deadline = tick_start + args.idle_seconds
                while time.perf_counter() < deadline:
                    wait_until(min(deadline, time.perf_counter() + 0.2))
                    samples.append(memory(proc))
                elapsed = time.perf_counter() - tick_start
                result.update(
                    idle_cpu_pct=(cpu(proc) - cpu_start) / elapsed * 100,
                    idle_observed_s=elapsed,
                    cpu_since_launch_ms=cpu(proc) * 1000,
                    memory={
                        k: statistics.median(s[k] for s in samples) for k in before
                    },
                    gpu_clients=gpu_memory(proc.pid),
                )
                if args.memory_maps:
                    result["memory_maps"] = [
                        mapping._asdict() for mapping in proc.memory_maps(grouped=True)
                    ]
                status = Path(f"/proc/{proc.pid}/status").read_text()
                result["lifetime_peak_rss_mib"] = next(
                    float(line.split()[1]) / 1024
                    for line in status.splitlines()
                    if line.startswith("VmHWM:")
                )
                with lock:
                    current = requests[request_index:]
                result["http_requests"] = len(current)
                expected = int(streaming)
                if len(current) != expected:
                    raise RuntimeError(
                        f"unexpected network/cache behavior: {len(current)} requests, expected {expected}"
                    )
                if scenario == "markdown_stream":
                    with sqlite3.connect(config_dir / "history.db") as db:
                        saved = db.execute(
                            "SELECT translation FROM history WHERE source=? AND model=? AND prompt_version=?",
                            (SOURCE, MODEL, "explain:v2"),
                        ).fetchone()
                    if saved is None or saved[0] != MARKDOWN.strip():
                        raise RuntimeError(
                            "client did not consume and cache the complete stream"
                        )
                    result["verified_complete_response"] = True
                if scenario == "vision_stream":
                    if not current[0].get("image_verified"):
                        raise RuntimeError(
                            "vision request did not contain the original PNG"
                        )
                    result["verified_original_image"] = True
                current_windows = json.loads(
                    subprocess.check_output(["niri", "msg", "-j", "windows"])
                )
                result["window_at_sample"] = next(
                    w["layout"]["window_size"]
                    for w in current_windows
                    if w.get("pid") == active.pid
                )
                action("close-window", window["id"])
                active.wait(timeout=5)
                if active.returncode != 0:
                    raise RuntimeError(f"app exited with {active.returncode}")
                return result
            except Exception as error:
                returncode = active.poll()
                if returncode is not None:
                    raise RuntimeError(
                        f"{prefix}: application exited with {returncode} during measurement"
                    ) from error
                raise
            finally:
                if active.poll() is None:
                    os.killpg(active.pid, signal.SIGTERM)
                    try:
                        active.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        os.killpg(active.pid, signal.SIGKILL)
                        active.wait()
                active = None

    def save():
        (root / "results.json").write_text(
            json.dumps(
                {"metadata": metadata, "results": results}, ensure_ascii=False, indent=2
            )
        )

    cpu_model = next(
        line.split(":", 1)[1].strip()
        for line in Path("/proc/cpuinfo").read_text().splitlines()
        if line.startswith("model name")
    )
    metadata = {
        "date": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "commit": subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=REPO, text=True
        ).strip(),
        "working_tree_dirty": bool(
            subprocess.check_output(
                ["git", "status", "--porcelain"], cwd=REPO, text=True
            ).strip()
        ),
        "kernel": platform.release(),
        "python": platform.python_version(),
        "cpu": cpu_model,
        "logical_cpus": psutil.cpu_count(),
        "ram_mib": psutil.virtual_memory().total / 2**20,
        "niri": json.loads(subprocess.check_output(["niri", "msg", "-j", "version"])),
        "binary_bytes": args.binary.stat().st_size,
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "output": str(root),
        "args": {
            k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()
        },
        "markdown_chars": len(MARKDOWN),
        "markdown_utf8_bytes": len(MARKDOWN.encode()),
        "chunks": math.ceil(len(MARKDOWN) / args.chunk_chars),
        "cache_hit_asserted_no_http": True,
        "vision_fixture_sha256": fixture_hash.hex() if fixture_hash else None,
        "seed": 20261130,
        "cpu_percent": "100% = one logical core",
        "startup": "Popen call to niri WindowOpenedOrChanged event; warm OS/shader cache; not presentation feedback",
        "cache_policy": "shared isolated HOME/cache; reset and seed SQLite before every launch",
        "stream_policy": "release identical stream after mapping and resizing; CPU sampled before release through 500 ms after DONE",
    }
    if args.baseline_binary is not None:
        metadata["baseline_binary_sha256"] = hashlib.sha256(
            args.baseline_binary.read_bytes()
        ).hexdigest()
    try:
        print(
            json.dumps({"output": str(root), "metadata": metadata}, ensure_ascii=False),
            flush=True,
        )
        for scenario in args.scenarios:
            for version in (baseline_version, "rust"):
                run(version, scenario, 0, warmup=True)
                print(f"warmup {scenario} {version}: OK", flush=True)
            count = (
                args.stream_rounds
                if scenario in ("markdown_stream", "vision_stream")
                else args.rounds
            )
            rng = random.Random(20261130)
            for number in range(1, count + 1):
                order = [baseline_version, "rust"]
                rng.shuffle(order)
                for version in order:
                    result = run(version, scenario, number)
                    results.append(result)
                    save()
                    print(
                        json.dumps(
                            {
                                "scenario": scenario,
                                "round": number,
                                "version": version,
                                "map_ms": round(result["map_ms"], 1),
                                "rss_mib": round(result["memory"]["rss_mib"], 1),
                                "pss_mib": round(result["memory"]["pss_mib"], 1),
                                "peak_rss_mb": round(
                                    result["lifetime_peak_rss_mib"] * 2**20 / 10**6, 1
                                ),
                                "idle_cpu_pct": round(result["idle_cpu_pct"], 2),
                                "stream_cpu_ms": result.get("stream_cpu_ms"),
                            }
                        ),
                        flush=True,
                    )
        print(
            f"Completed {len(results)} measured launches: {root / 'results.json'}",
            flush=True,
        )
        if args.max_rss_mb is not None:
            peak_bytes = max(
                r["lifetime_peak_rss_mib"] * 2**20
                for r in results
                if r["version"] == "rust"
            )
            if peak_bytes >= args.max_rss_mb * 10**6:
                raise SystemExit(
                    f"Rust peak {peak_bytes / 10**6:.2f} MB exceeds the strict {args.max_rss_mb:g} MB budget"
                )
    finally:
        windows.close()
        server.shutdown()
        if original_focus:
            subprocess.run(
                [
                    "niri",
                    "msg",
                    "action",
                    "focus-window",
                    "--id",
                    str(original_focus["id"]),
                ],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )


if __name__ == "__main__":
    main()
