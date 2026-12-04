# Pop Translate

[English](README_EN.md)

Linux 桌面划词翻译、概念解释、多轮对话和截图分析工具。全局快捷键启动弹窗，关闭后退出，无常驻后端。

主线的界面和后端均使用 **Rust**：使用 **GPUI / GPUI Kit** 绘制界面，Tokio + reqwest 处理请求，rusqlite 管理本地缓存。`./install.sh` 安装 Rust 版，不需要 Python、GTK 或 PyGObject。旧 Python/GTK 代码保留在 `pop_translate/`，可通过 `./install-gtk.sh` 回退。

## 功能

- **翻译**：中英文自动互译；编辑原文、复制、重新生成；译文按纯文本展示，保留换行和 Markdown 字面符号。
- **解释**：普通文字和代码/错误自动识别，简短/详细模式，流式 Markdown、代码块与可选择文本。
- **对话**：多轮上下文、停止、编辑用户消息后重放、重新生成、复制及清空上下文。
- **识图**：区域截图、附件预览与移除、智能分析/详细描述；开启上下文时每次追问均携带截图。
- **模型与配置**：OpenAI 兼容接口；自定义文本/视觉模型；思考开关、可折叠思考过程、usage 和生成速度；首次启动提供配置向导。
- **缓存**：沿用原配置目录和 SQLite 表结构；按原文、模型及提示词版本区分，24 小时未使用的记录过期；错误、取消和思考请求不写入缓存。
- **桌面集成**：Wayland/X11 剪贴板、kitty/ydotool 选词、calibre URL 入口；固定窗口时停止自动关闭，KDE 可尝试真正置顶。

## 构建和安装

需要较新的 Rust stable、C/C++ 编译工具、pkg-config，以及 GPUI 的 Linux 图形开发库。Fedora + niri/Wayland 的构建验证使用 Rust 1.100.0。不同发行版的依赖名称可参考 [GPUI Kit Linux 安装脚本](https://github.com/longbridge/gpui-kit/blob/main/script/install-linux.sh)。

Fedora 构建依赖示例：

```sh
sudo -A dnf install gcc gcc-c++ clang cmake make pkgconf-pkg-config \
  libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel wayland-devel \
  fontconfig-devel freetype-devel openssl-devel
```

系统须有可用的图形驱动。Wayland 选词安装 `wl-clipboard`；X11 使用 `xclip`。模拟复制可选 `ydotool` / `xdotool`，其中 ydotool 需要可用的守护进程与 socket。支持 Fedora 的 `/tmp/.ydotool_socket` 回退。

截图根据桌面调用已有工具：Wayland 可使用 `grim` + `slurp` 或 Snipaste；还支持 spectacle、gnome-screenshot、scrot。截图工具不随二进制捆绑。合成器可能限制窗口最小化、激活和置顶；可直接为 `pop-translate --vision` 绑定快捷键，在窗口打开前截图。

```sh
# 默认构建 release，安装到 ~/.local/bin，并注册 URL / calibre 集成
./install.sh

# 仅构建，不安装
cargo build --locked --release

# 调试安装到临时位置，不修改桌面注册
PREFIX=/tmp/pop-translate-stage POP_TRANSLATE_BUILD_PROFILE=debug ./install.sh --no-register
```

安装器支持 `PREFIX`、`CARGO_TARGET_DIR` 和 `POP_TRANSLATE_BUILD_PROFILE=debug|release`。确保安装目录的 `bin` 在 `PATH` 中。旧 GTK 版可显式运行 `./install-gtk.sh` 安装；该操作会覆盖同名命令。

## 使用

```sh
pop-translate                         # 模拟复制并读取选中文本，自动选择翻译或解释
pop-translate --empty                 # 空白弹窗 / 首次配置
pop-translate --text 'Hello world'    # 直接传入文字，不读取或覆盖剪贴板
pop-translate --text '这是什么意思' --tab explain
pop-translate --empty --tab chat
pop-translate --vision                # 区域截图并分析；也可使用 -i
pop-translate 'pop-translate://explain?q=hello%20world'
```

在桌面环境中，把 `pop-translate` 和 `pop-translate --vision` 绑定到习惯的全局快捷键。应用标识保留为 `com.translate.popup`，便于沿用 niri/KWin 等窗口规则。无操作三分钟后自动关闭；生成中和固定状态不自动关闭。

默认入口读取剪贴板图片时会自动进入识图模式，支持 PNG、JPEG、GIF 和 WebP；图片不会转成文字，也不会覆盖回剪贴板。每次发送的文字（包含上下文和对话历史，不含系统提示词和图片数据）超过 1000 字时，须点击“确认发送”后才会上传；取消或按 Esc 会保留输入内容。

修复 Wayland 剪贴板写入的超时等待后，Arch Linux / niri 上划词触发到弹窗出现的三轮中位耗时从 **2.26 秒降到 0.27 秒**，不含模型响应时间。若划词启动慢，可用 `--text` 绕过剪贴板做对照。见 [划词弹窗延迟记录](docs/gpui-implementation.md#划词弹窗延迟)。

### 窗口内快捷键

| 按键 | 功能 |
| --- | --- |
| `S` / `W` / `C` / `V` | 翻译 / 解释 / 对话 / 识图 |
| `E` | 编辑原文 |
| `R` | 重新生成 |
| `Y` | 复制当前结果 |
| `F` | 在浏览器中搜索原文，或打开原文中的 URL |
| `T` | 切换思考模式 |
| `X` | 对话/识图上下文开关 |
| `P` | 固定窗口；KDE 尝试置顶 |
| `Enter` / `Shift+Enter` | 对话发送 / 换行 |
| `Ctrl+Enter` | 应用原文或消息编辑 |
| `Esc` | 优先停止生成，再取消编辑、收起帮助/设置或移出输入框，最后关闭 |

输入框中禁用单字母快捷键。模型框支持输入自定义名称，按回车或移开焦点提交。

## 配置与兼容

默认目录为 `~/.config/pop-translate/`：`config.json` 保存配置，`history.db` 保存缓存。原 GTK 版的配置和数据库可继续读取。配置写入采用原子替换，Unix 下文件权限为 `0600`。

| 环境变量 | 含义 |
| --- | --- |
| `POP_TRANSLATE_API_KEY` | API 密钥，优先于配置文件 |
| `POP_TRANSLATE_API_URL` | 完整的 chat/completions 接口地址 |
| `POP_TRANSLATE_MODEL` | 文本模型 |
| `POP_TRANSLATE_VISION_MODEL` | 视觉模型 |
| `POP_TRANSLATE_CONFIG_DIR` | 替换默认配置/缓存目录 |
| `POP_TRANSLATE_LOG_LEVEL` | 日志过滤级别，默认 `warn` |
| `POP_TRANSLATE_RENDERER` | Wayland 默认使用低内存软件渲染，设为 `wgpu` 可使用 GPU 渲染。X11 使用 GPU 渲染。 |

也可使用 `--config-dir /path/to/directory` 隔离配置和缓存。排查问题和自动化验证应使用本地模拟接口及假密钥，避免调用真实付费服务。

默认接口/模型沿用旧版配置：DeepSeek 的 chat/completions 地址及 `deepseek-flash`。模型是否支持图像、思考及具体请求字段，由所连接的服务决定，请按服务商实际能力配置。

### calibre

安装时或手动执行 `pop-translate --register` 注册 `pop-translate://` 处理器。若发现 calibre 阅读器配置，会保留其他字段并备份后设置网络搜索地址为：

```text
pop-translate://explain?q={q}
```

也可手工在 calibre 阅读器的网络搜索 URL 设置中填写此地址。

## 开发与验证

```sh
cargo fmt --check
cargo test --no-default-features       # Rust 后端及本机 HTTP 模拟测试
cargo test --features ui-tests --lib   # 包含 GPUI 无头交互/布局测试
cargo run -- --empty
```

`src/` 内含配置、缓存、API、提示词/业务逻辑、桌面适配、状态机和 GPUI 界面。架构及验证边界见 [实施记录](docs/gpui-implementation.md)。自动化文本输入检查不等于真实 Fcitx5/IBus 候选窗验证；跨桌面截图、置顶和输入法仍需在对应环境实测。默认 Wayland 渲染路径在本机 niri 的四个测试场景中峰值 RSS 低于 100 MB，见 [内存优化报告](docs/memory-optimization.md)。早期 GPU 渲染版的结果见 [Rust/GTK 性能测试报告](docs/performance-comparison.md)。

## 许可

项目使用 [MIT License](LICENSE)。GPUI Kit、GPUI 及其依赖适用各自开源许可；以固定版本的依赖许可为准。仓库内旧 GTK 图标的许可说明保留于原目录。
