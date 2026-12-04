# Pop Translate

[中文](README.md)

A Linux popup for selection translation, explanations, multi-turn chat, and screenshot analysis. Bind it to a desktop shortcut; closing the window exits the application without a resident backend.

**Both the UI and backend are Rust**. The UI uses GPUI / GPUI Kit; Tokio and reqwest handle requests, and rusqlite manages the cache. The executable installed by `./install.sh` needs no Python, GTK, or PyGObject runtime. The legacy `pop_translate/` implementation remains available through `./install-gtk.sh`.

## Features

- Bidirectional Chinese/English translation, source editing, copy and regenerate. Translations remain selectable plain text with literal Markdown characters and line breaks.
- Explanations with text/code detection, short/detailed modes, streamed Markdown and code blocks.
- Chat with context controls, cancellation, user-message editing and replay, regeneration and clearing.
- Screenshot attachments, preview/removal, smart/detailed analysis, and image-aware follow-up questions while context is enabled.
- OpenAI-compatible endpoints, custom text/vision models, shared thinking controls, collapsible reasoning, usage and generation speed.
- Compatible config/database locations and version/model/source cache keys; entries expire after 24 hours without use. Failed, cancelled and thinking requests are not cached.
- Wayland/X11 clipboard adapters, kitty/ydotool copy support, URL/calibre integration, and pinning that disables inactivity close. Actual keep-above is attempted on KDE.

## Build and install

Use a recent Rust stable toolchain, a C/C++ toolchain, pkg-config and GPUI's Linux graphics development libraries. The Fedora build was verified with niri/Wayland and Rust 1.100.0. See the [GPUI Kit dependency script](https://github.com/longbridge/gpui-kit/blob/main/script/install-linux.sh) for distribution-specific dependencies.

Fedora example:

```sh
sudo -A dnf install gcc gcc-c++ clang cmake make pkgconf-pkg-config \
  libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel wayland-devel \
  fontconfig-devel freetype-devel openssl-devel
```

A working graphics driver is required. Install `wl-clipboard` for Wayland selection or `xclip` for X11. Automatic copying optionally uses `ydotool` or `xdotool`; ydotool needs an accessible daemon/socket. Fedora's `/tmp/.ydotool_socket` fallback is supported.

Screenshot capture delegates to installed tools: `grim` + `slurp`, Snipaste, spectacle, gnome-screenshot or scrot, depending on the session. Window minimization, activation and keep-above remain subject to compositor policy. Binding `pop-translate --vision` captures before the popup opens.

```sh
./install.sh                   # locked release build, install and register
cargo build --locked --release # build only

# Stage an install without changing desktop/URL/calibre settings
PREFIX=/tmp/pop-translate-stage POP_TRANSLATE_BUILD_PROFILE=debug ./install.sh --no-register
```

The installer supports `PREFIX` (default `~/.local`), `CARGO_TARGET_DIR` and `POP_TRANSLATE_BUILD_PROFILE=debug|release`. Add the prefix's `bin` directory to `PATH`. Running `./install-gtk.sh` explicitly installs the legacy version and overwrites the command of the same name.

## Usage

```sh
pop-translate
pop-translate --empty
pop-translate --text 'Hello world'
pop-translate --text 'Explain ownership' --tab explain
pop-translate --empty --tab chat
pop-translate --vision          # also -i
pop-translate 'pop-translate://explain?q=hello%20world'
```

The default command simulates copy and reads selection; `--text` and URL input bypass clipboard access. Bind `pop-translate` and `pop-translate --vision` to global shortcuts in your desktop environment. The app id remains `com.translate.popup`. The window closes after three minutes of inactivity unless pinned or generating.

Clipboard images automatically open Vision mode (PNG, JPEG, GIF and WebP), preserving the image bytes and clipboard. Sending more than 1,000 text characters requires explicit confirmation, including context and conversation history but excluding system instructions and image data. Cancel or Esc keeps the input intact.

After fixing the Wayland clipboard write timeout, the median time from triggering selection translation to seeing the popup fell from **2.26 s to 0.27 s** over three runs on Arch Linux with niri, excluding model response time. If selection translation starts slowly, compare it with `--text`, which bypasses the clipboard. See the [selection startup notes](docs/gpui-implementation.md#划词弹窗延迟).

| Key | Action |
| --- | --- |
| `S` / `W` / `C` / `V` | Translate / Explain / Chat / Vision |
| `E` / `R` / `Y` / `F` | Edit source / regenerate / copy result / search source |
| `T` / `X` / `P` | Thinking / chat or vision context / pin |
| `Enter` / `Shift+Enter` | Send / newline in chat |
| `Ctrl+Enter` | Apply source or message edit |
| `Esc` | Stop first, then dismiss editing/help/settings or input focus, finally close |

Single-letter shortcuts do not intercept input text. Press Enter or move focus out of the model input to commit a custom name.

## Configuration

The default directory is `~/.config/pop-translate/`, containing `config.json` and `history.db`. Existing GTK configuration/cache files remain readable. Config writes are atomic with Unix file mode `0600`.

Environment variables override saved settings:

| Variable | Purpose |
| --- | --- |
| `POP_TRANSLATE_API_KEY` | API key |
| `POP_TRANSLATE_API_URL` | Full chat/completions URL |
| `POP_TRANSLATE_MODEL` | Text model |
| `POP_TRANSLATE_VISION_MODEL` | Vision model |
| `POP_TRANSLATE_CONFIG_DIR` | Alternative config/cache directory |
| `POP_TRANSLATE_LOG_LEVEL` | Logging filter, default `warn` |
| `POP_TRANSLATE_RENDERER` | Wayland defaults to low-memory software rendering. Set `wgpu` for GPU rendering. X11 uses GPU rendering. |

`--config-dir /path/to/directory` also isolates configuration and cache. Development should use a localhost mock and fake credentials, with real provider environment variables removed.

The original default endpoint/model values are retained (DeepSeek chat/completions and `deepseek-flash`). Configure names and capabilities according to your provider; image support, thinking and optional request fields depend on the service.

Installation, or `pop-translate --register`, registers the URL handler. If the calibre viewer config exists, the application backs it up and updates only its network-search URL to:

```text
pop-translate://explain?q={q}
```

This can also be entered manually in calibre's viewer preferences.

## Development

```sh
cargo fmt --check
cargo test --no-default-features
cargo test --features ui-tests --lib
cargo run -- --empty
```

See [implementation and validation notes](docs/gpui-implementation.md) for the module map and verification boundaries. Headless Unicode/input tests do not validate an actual Fcitx5/IBus candidate window. Cross-desktop screenshots, pinning and real IME behavior need testing in those environments. The default Wayland renderer stayed below 100 MB peak RSS in all four scenarios tested on niri; see the [memory optimization report](docs/memory-optimization.md). The [Rust/GTK performance report](docs/performance-comparison.md) covers the earlier GPU-rendered build.

## License

The project is [MIT licensed](LICENSE). GPUI, GPUI Kit and other dependencies have their own licenses. The legacy GTK icon license remains in its original directory.
