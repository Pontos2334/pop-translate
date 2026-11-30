# Repository Guidelines

## Project Structure

Pop Translate is a Linux popup with a Rust 2024 backend and a GPUI interface. `src/main.rs` and `src/cli.rs` handle launch and arguments; `src/desktop.rs` handles clipboard and capture. Keep UI work in `src/ui.rs`, request state in `src/state.rs`, and model transport and caching in `src/api.rs`, `src/service.rs`, and `src/history.rs`.

`tests/` holds Rust integration tests, font fixtures, and legacy pytest coverage. The GPUI tests also use `screenshot_v3.png`. Find implementation notes and benchmark data in `docs/`, the benchmark runner in `scripts/`, and patched GPUI crates in `vendor/`. `pop_translate/` and `install-gtk.sh` provide the legacy GTK fallback; the Rust application must run without Python or GTK.

## Build and Development

- `cargo build --locked --release` builds the distributable binary with the locked dependencies.
- `cargo run --locked -- --empty` opens the popup without reading the selection.
- `PREFIX=/tmp/pop-translate-stage ./install.sh --no-register` tests installation without modifying desktop registrations.

## Coding Style

Use `cargo fmt` and verify with `cargo fmt --check`. Follow Rust's four-space indentation, `snake_case` for modules and functions, and `PascalCase` for types. Pass clipboard text through stdin or argument arrays; never interpolate it into shell commands. Preserve existing CLI, config, and SQLite cache compatibility.

## Testing

Run `cargo test --locked --no-default-features` for core and loopback HTTP tests. For UI changes, also run `cargo test --locked --features ui-tests --lib -- --test-threads=1`. Name regression tests for the behavior they verify, such as `clipboard_write_does_not_wait_for_background_owner`. Use an isolated `--config-dir`, fake credentials, and a loopback mock for manual testing. Check compositor-specific behavior in a real session and record the desktop used.

## Commits and Pull Requests

Follow the recent `type(scope): summary` pattern, such as `fix(desktop): avoid clipboard startup timeout`; omit the scope when it adds no clarity. Explain the cause and validation in the body for nontrivial changes. In pull requests, describe the user-visible effect, list the checks run, link related issues when available, and include screenshots for visible UI changes.
