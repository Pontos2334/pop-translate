//! Desktop integration uses argument arrays only; selected text is never shell code.
use anyhow::{Context, Result, anyhow};
use std::{
    path::{Path, PathBuf},
    process::{ExitStatus, Output, Stdio},
    sync::Arc,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Command};

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland")
}
fn exists(p: &str) -> bool {
    which::which(p).is_ok()
}
pub async fn run(
    program: &str,
    args: &[&str],
    input: Option<&str>,
    seconds: u64,
) -> Result<Output> {
    run_env(program, args, input, seconds, None).await
}
async fn run_env(
    program: &str,
    args: &[&str],
    input: Option<&str>,
    seconds: u64,
    env: Option<(&str, &str)>,
) -> Result<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some((k, v)) = env {
        cmd.env(k, v);
    }
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = cmd.spawn().with_context(|| format!("无法启动 {program}"))?;
    let operation = async move {
        if let Some(text) = input {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(text.as_bytes()).await?;
                stdin.shutdown().await?;
            }
        }
        child.wait_with_output().await
    };
    tokio::time::timeout(Duration::from_secs(seconds), operation)
        .await
        .context("桌面命令执行超时")?
        .context("桌面命令执行失败")
}
#[derive(Debug)]
pub enum Selection {
    Text(String),
    Image(Screenshot),
}

fn image_extension(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

fn selection_type(types: &str) -> Result<Option<&str>> {
    let types: Vec<_> = types.lines().map(str::trim).collect();
    // An image can also offer a filename or HTML. Prefer its actual pixels.
    if let Some(mime) = types.iter().find(|mime| image_extension(mime).is_some()) {
        return Ok(Some(mime));
    }
    anyhow::ensure!(
        !types.iter().any(|mime| mime.starts_with("image/")),
        "剪贴板图片格式不受支持，请复制 PNG、JPEG、GIF 或 WebP 图片"
    );
    for preferred in [
        "text/plain;charset=utf-8",
        "text/plain",
        "UTF8_STRING",
        "TEXT",
        "STRING",
    ] {
        if let Some(mime) = types.iter().find(|mime| **mime == preferred) {
            return Ok(Some(mime));
        }
    }
    Ok(types.into_iter().find(|mime| mime.starts_with("text/")))
}

fn selection_from_bytes(mime: &str, bytes: Vec<u8>) -> Result<Option<Selection>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    if let Some(extension) = image_extension(mime) {
        let matches = match extension {
            "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "jpg" => bytes.starts_with(b"\xff\xd8\xff"),
            "gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
            "webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
            _ => unreachable!(),
        };
        anyhow::ensure!(matches, "剪贴板图片数据与格式不符，请重新复制图片");
        let directory = Arc::new(tempfile::tempdir()?);
        let path = directory.path().join(format!("clipboard.{extension}"));
        std::fs::write(&path, bytes)?;
        return Ok(Some(Selection::Image(Screenshot {
            path,
            _directory: Some(directory),
        })));
    }
    let text = String::from_utf8(bytes).context("剪贴板内容不是有效的 UTF-8 文本")?;
    anyhow::ensure!(!text.contains('\0'), "剪贴板内容包含二进制数据，已取消读取");
    let text = text.trim();
    Ok((!text.is_empty()).then(|| Selection::Text(text.into())))
}

async fn read_selection(
    program: &str,
    base_args: &[&str],
    wayland: bool,
) -> Result<Option<Selection>> {
    let mut args = base_args.to_vec();
    args.extend(if wayland {
        vec!["--list-types"]
    } else {
        vec!["-o", "-target", "TARGETS"]
    });
    let output = match run(program, &args, None, 2).await {
        Ok(output) if output.status.success() => output,
        _ => return Ok(None),
    };
    let types = String::from_utf8(output.stdout).context("无法读取剪贴板格式列表")?;
    let Some(mime) = selection_type(&types)? else {
        return Ok(None);
    };
    let mut args = base_args.to_vec();
    args.extend(if wayland {
        vec!["--no-newline", "--type", mime]
    } else {
        vec!["-o", "-target", mime]
    });
    let output = run(program, &args, None, 2).await?;
    anyhow::ensure!(output.status.success(), "无法读取剪贴板内容，请重新复制");
    selection_from_bytes(mime, output.stdout)
}

pub async fn get_selection() -> Result<Option<Selection>> {
    let wayland = is_wayland();
    let commands: Vec<(&str, Vec<&str>)> = if wayland {
        vec![("wl-paste", vec![]), ("wl-paste", vec!["--primary"])]
    } else {
        vec![
            ("xclip", vec!["-selection", "clipboard"]),
            ("xclip", vec!["-selection", "primary"]),
        ]
    };
    for (p, a) in commands {
        if let Some(selection) = read_selection(p, &a, wayland).await? {
            return Ok(Some(selection));
        }
    }
    Ok(None)
}

async fn write_clipboard(program: &str, args: &[&str], text: &str) -> Result<ExitStatus> {
    // Clipboard owners can fork and keep their output descriptors open after
    // the original command exits. Wait for that command, not for a pipe's EOF.
    let mut child = Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("无法启动 {program}"))?;
    let operation = async {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes()).await?;
        }
        child.wait().await
    };
    tokio::time::timeout(Duration::from_secs(2), operation)
        .await
        .context("写入剪贴板超时")?
        .context("剪贴板命令执行失败")
}

pub async fn copy_text(text: &str) -> Result<()> {
    if is_wayland()
        && write_clipboard("wl-copy", &[], text)
            .await
            .is_ok_and(|status| status.success())
    {
        return Ok(());
    }
    let status = write_clipboard("xclip", &["-selection", "clipboard"], text)
        .await
        .context("复制失败，请安装 wl-clipboard 或 xclip")?;
    anyhow::ensure!(status.success(), "复制到剪贴板失败");
    Ok(())
}
async fn copy_from_kitty() -> bool {
    let mut addresses = Vec::new();
    if let Ok(a) = std::env::var("KITTY_LISTEN_ON") {
        if !a.is_empty() {
            addresses.push(if a.starts_with("unix:") || a.starts_with("tcp:") {
                a
            } else {
                format!("unix:{a}")
            });
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let own_uid = std::env::var_os("HOME")
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.uid());
        if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("mykitty") {
                    if let Ok(m) = e.metadata() {
                        if m.file_type().is_socket() && Some(m.uid()) == own_uid {
                            addresses.push(format!("unix:{}", e.path().display()));
                        }
                    }
                }
            }
        }
    }
    for a in addresses {
        if let Ok(out) = run("kitty", &["@", "--to", &a, "ls"], None, 1).await {
            let focused = serde_json::from_slice::<serde_json::Value>(&out.stdout)
                .ok()
                .and_then(|v| {
                    v.as_array()
                        .map(|a| a.iter().any(|w| w["is_focused"].as_bool() == Some(true)))
                })
                .unwrap_or(false);
            if focused
                && run(
                    "kitty",
                    &[
                        "@",
                        "--to",
                        &a,
                        "action",
                        "--match",
                        "state:focused",
                        "copy_to_clipboard",
                    ],
                    None,
                    1,
                )
                .await
                .is_ok_and(|o| o.status.success())
            {
                return true;
            }
        }
    }
    false
}
pub async fn simulate_copy() {
    if is_wayland() {
        if copy_from_kitty().await {
            return;
        }
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let fallback = if !Path::new(&runtime).join(".ydotool_socket").exists()
            && std::env::var_os("YDOTOOL_SOCKET").is_none()
        {
            Some(("YDOTOOL_SOCKET", "/tmp/.ydotool_socket"))
        } else {
            None
        };
        let _ = run_env(
            "ydotool",
            &["key", "29:1", "110:1", "110:0", "29:0"],
            None,
            1,
            fallback,
        )
        .await;
    } else {
        let _ = run("xdotool", &["key", "ctrl+Insert"], None, 1).await;
    }
    tokio::time::sleep(Duration::from_millis(70)).await;
}

#[derive(Clone, Debug)]
pub struct Screenshot {
    pub path: PathBuf,
    _directory: Option<Arc<tempfile::TempDir>>,
}
impl Screenshot {
    pub fn existing(path: PathBuf) -> Result<Self> {
        anyhow::ensure!(path.is_file(), "图片文件不存在");
        Ok(Self {
            path,
            _directory: None,
        })
    }
}
fn valid_image(p: &Path) -> bool {
    p.metadata().is_ok_and(|m| m.len() > 0)
}
pub async fn capture_screenshot() -> Result<Option<Screenshot>> {
    let directory = Arc::new(tempfile::tempdir()?);
    let path = directory.path().join("capture.png");
    let p = path.to_string_lossy().to_string();
    let shot = Screenshot {
        path: path.clone(),
        _directory: Some(directory),
    };
    if is_wayland() && exists("grim") && exists("slurp") {
        let geometry = run("slurp", &[], None, 120).await?;
        if !geometry.status.success() {
            return Ok(None);
        }
        let geometry = String::from_utf8_lossy(&geometry.stdout).trim().to_owned();
        if geometry.is_empty() {
            return Ok(None);
        }
        let o = run("grim", &["-g", &geometry, &p], None, 10).await?;
        anyhow::ensure!(o.status.success() && valid_image(&path), "区域截图失败");
        return Ok(Some(shot));
    }
    let snipaste = ["Snipaste", "snipaste"].into_iter().find(|p| exists(p));
    if let Some(exe) = snipaste {
        let running = run("pgrep", &["-x", exe], None, 1)
            .await
            .is_ok_and(|o| o.status.success());
        if !running {
            let mut startup = Command::new(exe);
            startup
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let _ = startup.spawn();
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let mut child = Command::new(exe)
            .args(["snip", "-o", &p])
            .kill_on_drop(true)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        for _ in 0..2400 {
            if valid_image(&path) {
                return Ok(Some(shot));
            }
            if child.try_wait()?.is_some_and(|s| !s.success()) {
                return Ok(None);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        return Err(anyhow!("截图超时，请重试"));
    }
    for (program, args) in [
        ("spectacle", vec!["-r", "-b", "-o", &p]),
        ("gnome-screenshot", vec!["-a", "-f", &p]),
        ("scrot", vec!["-s", &p]),
    ] {
        if exists(program) {
            let output = run(program, &args, None, 120).await?;
            return Ok(if output.status.success() && valid_image(&path) {
                Some(shot)
            } else {
                None
            });
        }
    }
    Err(anyhow!(
        "未找到截图工具。Wayland 请安装 grim 和 slurp；其他桌面可使用 Snipaste、spectacle、gnome-screenshot 或 scrot"
    ))
}
pub fn search_url(text: &str) -> String {
    let s = text.trim();
    if let Ok(u) = url::Url::parse(s) {
        if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() {
            return s.into();
        }
    }
    if regex::Regex::new(r"^[A-Za-z0-9.-]+\.[A-Za-z]{2,}([/?#].*)?$")
        .unwrap()
        .is_match(s)
        && !s.contains(' ')
    {
        return format!("https://{s}");
    }
    let mut u = url::Url::parse("https://www.bing.com/search").unwrap();
    u.query_pairs_mut().append_pair("q", s);
    u.into()
}
pub async fn open_url(url: &str) -> Result<()> {
    let out = run("xdg-open", &[url], None, 10).await?;
    anyhow::ensure!(out.status.success(), "打开链接失败");
    Ok(())
}
pub async fn kde_keep_above(pinned: bool) -> Result<()> {
    let script = format!(
        "(function() {{ const windows=workspace.windowList(); for (const w of windows) {{ if(w.pid==={}){{w.keepAbove={};break;}} }} }})();",
        std::process::id(),
        pinned
    );
    let script_file = tempfile::Builder::new()
        .prefix("pop_translate_pin_")
        .suffix(".js")
        .tempfile()?;
    std::fs::write(script_file.path(), script)?;
    let plugin = format!("pop_translate_pin_{}", std::process::id());
    let call = |method: &str, args: Vec<String>| {
        let mut v = vec![
            "call".to_owned(),
            "--session".into(),
            "--dest".into(),
            "org.kde.KWin".into(),
            "--object-path".into(),
            "/Scripting".into(),
            "--method".into(),
            format!("org.kde.kwin.Scripting.{method}"),
        ];
        v.extend(args);
        v
    };
    let args = call(
        "loadScript",
        vec![
            script_file.path().to_string_lossy().into_owned(),
            plugin.clone(),
        ],
    );
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    let out = run("gdbus", &args, None, 2).await?;
    anyhow::ensure!(out.status.success(), "当前桌面不支持 KDE 置顶接口");
    let args = call("start", vec![]);
    let a = args.iter().map(String::as_str).collect::<Vec<_>>();
    let out = run("gdbus", &a, None, 2).await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let args = call("unloadScript", vec![plugin]);
    let a = args.iter().map(String::as_str).collect::<Vec<_>>();
    let _ = run("gdbus", &a, None, 2).await;
    anyhow::ensure!(out.status.success(), "窗口置顶失败");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_images_take_priority_over_text_representations() {
        assert_eq!(
            selection_type("text/plain\nimage/png\ntext/html\n").unwrap(),
            Some("image/png")
        );
        assert_eq!(
            selection_type("image/jpeg\nUTF8_STRING\n").unwrap(),
            Some("image/jpeg")
        );
        assert_eq!(
            selection_type("TEXT\nSTRING\nUTF8_STRING\n").unwrap(),
            Some("UTF8_STRING")
        );
        assert!(selection_type("image/svg+xml\ntext/plain\n").is_err());
        assert_eq!(selection_type("application/octet-stream\n").unwrap(), None);
    }

    #[test]
    fn clipboard_binary_is_never_lossily_decoded_as_text() {
        assert!(selection_from_bytes("text/plain", b"\x89PNG\r\n\x1a\n".to_vec()).is_err());
        assert!(selection_from_bytes("text/plain", b"GIF89a\0binary".to_vec()).is_err());
        assert!(selection_from_bytes("image/png", b"not an image".to_vec()).is_err());
        let Some(Selection::Text(text)) =
            selection_from_bytes("text/plain", "  你好 $() 🌏\n".as_bytes().to_vec()).unwrap()
        else {
            panic!("expected text");
        };
        assert_eq!(text, "你好 $() 🌏");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn clipboard_reads_explicit_image_types_on_wayland_and_x11() {
        use std::os::unix::fs::PermissionsExt;
        let fixture =
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/screenshot_v3.png")).unwrap();
        for wayland in [true, false] {
            let directory = tempfile::tempdir().unwrap();
            let program = directory.path().join("clipboard-reader");
            std::fs::write(program.with_extension("png"), &fixture).unwrap();
            let script = if wayland {
                "#!/bin/sh\ncase \"$*\" in\n'--list-types') printf 'text/plain\\nimage/png\\n';;\n'--no-newline --type image/png') cat \"$0.png\";;\n*) exit 64;;\nesac\n"
            } else {
                "#!/bin/sh\ncase \"$*\" in\n'-selection clipboard -o -target TARGETS') printf 'UTF8_STRING\\nimage/png\\n';;\n'-selection clipboard -o -target image/png') cat \"$0.png\";;\n*) exit 64;;\nesac\n"
            };
            std::fs::write(&program, script).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
            let args = if wayland {
                vec![]
            } else {
                vec!["-selection", "clipboard"]
            };
            let Some(Selection::Image(image)) =
                read_selection(program.to_str().unwrap(), &args, wayland)
                    .await
                    .unwrap()
            else {
                panic!("expected image");
            };
            assert_eq!(std::fs::read(&image.path).unwrap(), fixture);
            let path = image.path.clone();
            let retained = image.clone();
            drop(image);
            assert!(path.exists());
            drop(retained);
            assert!(!path.exists());
        }
    }

    #[test]
    fn search_preserves_urls_and_encodes_shell_characters() {
        assert_eq!(search_url("example.com/path"), "https://example.com/path");
        assert_eq!(
            search_url("https://example.com/?a=b"),
            "https://example.com/?a=b"
        );
        assert!(search_url("$(touch /tmp/x)").starts_with("https://www.bing.com/search?q=%24%28"));
    }
    #[tokio::test]
    async fn command_input_and_nonzero_status() {
        let o = run("cat", &[], Some("你好 $()"), 2).await.unwrap();
        assert_eq!(String::from_utf8(o.stdout).unwrap(), "你好 $()");
        assert!(run("/definitely/missing", &[], None, 1).await.is_err());
    }
    #[tokio::test]
    async fn clipboard_write_does_not_wait_for_background_owner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard");
        let status = write_clipboard(
            "sh",
            &[
                "-c",
                "cat > \"$1\" || exit; sleep 3 &",
                "clipboard-owner",
                path.to_str().unwrap(),
            ],
            "hello $()",
        )
        .await
        .unwrap();
        assert!(status.success());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "hello $()");
    }
    #[test]
    fn temporary_screenshot_is_cleaned_after_last_reference() {
        let d = Arc::new(tempfile::tempdir().unwrap());
        let p = d.path().join("x.png");
        std::fs::write(&p, b"x").unwrap();
        let s = Screenshot {
            path: p.clone(),
            _directory: Some(d),
        };
        let s2 = s.clone();
        drop(s);
        assert!(p.exists());
        drop(s2);
        assert!(!p.exists());
    }
}
