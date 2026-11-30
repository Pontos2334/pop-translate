# Repository guidance

Pop Translate is a Linux popup for translation, explanation, chat, and screenshot analysis. On `feat/gpui-rust`, the default product is a single Rust executable with GPUI / GPUI Kit UI and a Rust backend. Do not introduce a Python or GTK runtime dependency into that path. `pop_translate/` and `install-gtk.sh` are the unchanged legacy reference and fallback.

## Commands

```sh
cargo fmt --check
cargo test --no-default-features
cargo test --features ui-tests --lib
cargo build --locked
cargo run -- --empty
./install.sh                         # release build, install and register
PREFIX=/tmp/pop-translate-stage POP_TRANSLATE_BUILD_PROFILE=debug ./install.sh --no-register
```

Use a separate `--config-dir` and a localhost mock for development. Never use saved API credentials or a live paid provider for automated tests. Environment variables override saved settings, so sanitize `POP_TRANSLATE_*` when launching test instances. Do not install over the user's existing binary merely to test the installer.

## Rust architecture

- `src/main.rs`, `src/cli.rs`: argument/URL entry, selection or capture before window creation, Tokio lifecycle.
- `src/config.rs`: compatible configuration, environment overrides, migration, validation, atomic private saves.
- `src/history.rs`: original history.db schema, WAL, TTL and version/model/source cache keys.
- `src/prompts.rs`, `src/service.rs`: routing, original prompt contracts, message/image contexts and caching.
- `src/api.rs`: reqwest + rustls, incremental SSE, reasoning/usage, bounded retries and sanitized errors.
- `src/state.rs`: generation IDs, partial streaming, cancellation, edit/replay and usage state independent of UI.
- `src/desktop.rs`: bounded cancellable subprocesses, clipboard, kitty/ydotool, screenshot tools and KWin pinning.
- `src/integrations.rs`: desktop/URL registration and conservative calibre JSON updates with backups.
- `src/ui.rs`: native GPUI tabs, settings, retained text states, Tokio jobs bridged with channels, input subscriptions and layout tests.
- `tests/api_transport.rs`: real loopback HTTP transport and cancellation tests.

## Behavior to preserve

Keep all four pages and existing CLI/config/database compatibility. Direct `--text` and URL inputs must not alter the clipboard. Cache only successful eligible responses; stop and close must abort requests. Generation IDs must reject late events. Editing a user message truncates only subsequent conversation. Context-off must not leak prior text or screenshots into messages.

Keep the quiet source preview and purple/light palette. Main content scrolls independently from the footer and composer. Translation and user messages are plain selectable text; explanations and assistant messages support Markdown. Input widgets process their own Enter events before submission; single-letter navigation must not consume typed text. Include Unicode, narrow-window and scroll checks when changing UI.

Pinning always suppresses inactivity close; actual keep-above and activation depend on the compositor. Keep `com.translate.popup` as the app id. Use the same locked GPUI dependency family; do not mix GPUI types from unrelated snapshots. Full validation details and known platform limits belong in `docs/gpui-implementation.md`.

Legacy tests can be run with `python3 -m pytest tests/`; GTK layout tests are opt-in via `POP_TRANSLATE_TEST_UI=1`. These do not replace Rust tests.
