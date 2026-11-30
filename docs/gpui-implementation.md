# Rust + GPUI 实施记录

日期：2026-11-30。分支：`feat/gpui-rust`，基线：`origin/master`（`be6b436`）。

用户确认前后端全部使用 Rust。早期可行性报告中的 Python 子进程方案已被替代。默认运行路径为单个 Rust/GPUI 二进制，不调用 Python、GTK 或 PyGObject；旧实现仅保留作对照与显式回退。

## 实现清单

以下勾选表示已完成实现，并通过下述相应自动化、模拟或本机检查；不表示已经在所有桌面环境和模型供应商上验证。

- [x] 翻译：自动中英互译、选词入口、原文编辑、复制、重生成、自定义模型、流式状态；译文保留纯文本格式。
- [x] 解释：普通/代码识别、简短/详细、Markdown、思考过程、复制及重生成。
- [x] 对话：多轮上下文、停止、编辑用户消息并重放、重生成、清空、复制、思考联动；与识图分别保留输入草稿。
- [x] 识图：截图工具适配、附件预览/移除、首次分析、智能/详细、多轮携图追问、编辑及重生成。
- [x] 配置：密钥遮罩/显示、格式检查和原子保存、原配置/环境变量兼容；不发送额外请求验证密钥。
- [x] API：OpenAI 兼容消息、SSE、思考字段别名、usage、超时、有限重试、stream_options 回退、取消和脱敏。
- [x] SQLite：沿用路径与表结构、WAL、旧表迁移、缓存键、24 小时过期；错误、取消及思考请求不写入缓存。
- [x] 桌面：Wayland/X11 适配、kitty/ydotool、截图工具、KDE 置顶接口、固定时禁用自动关闭。
- [x] CLI/calibre：`--text`、`--tab`、`--vision`/`-i`、URL handler、应用入口、保留其他 calibre 配置并备份；直接传文路径不操作剪贴板。
- [x] 界面：快捷键、Esc 优先停止、焦点恢复、模型框回车、独立滚动区、窄窗口、长 Markdown、原文按实际换行高度折叠、底栏和输入区。
- [x] 安装：锁定依赖构建 Rust 二进制、URL/calibre 注册、可选临时前缀和跳过注册、无 Python/GTK 运行时依赖。
- [x] 文档：中英文 README、开发指引、历史调研与当前架构的边界说明。

## 架构

- `src/main.rs`、`src/cli.rs`：CLI、URL、窗口创建前的选词/截图、Tokio 生命周期。
- `src/config.rs`：旧配置迁移、环境变量覆盖、校验、私有权限与原子保存。
- `src/history.rs`：兼容 SQLite、缓存键、WAL、迁移及过期。
- `src/prompts.rs`、`src/service.rs`：主分支提示词、自动路由、上下文和图像消息、业务请求/缓存。
- `src/api.rs`：Rustls HTTPS、增量 SSE、JSON 回退、usage/思考事件、有限重试及错误脱敏。
- `src/desktop.rs`：带超时和取消清理的命令适配；使用参数数组，不把选中文字交给 shell 执行。
- `src/state.rs`：独立于 UI 的请求代次、流式状态、停止、编辑/重放和速度统计。
- `src/integrations.rs`：桌面入口、URL 注册和保守的 calibre JSON 更新。
- `src/ui.rs`：GPUI 四页面、配置与交互；Tokio 作业通过异步通道更新 UI；输入框自己的 Enter 事件负责提交。

固定 `gpui-kit = 0.11.0`，与其内部 `gpui-pre 0.3.14` 系列配套，提交 `Cargo.lock`。升级时应整体验证，不混用不同快照的 GPUI 类型。主题修改通过 `Theme::update` 同步组件渲染 token；页头图标随二进制嵌入。

内存优化在 `vendor/gpui-pre-wgpu` 保留同版本依赖，通过 `[patch.crates-io]` 将字体族的预加载改为元数据匹配后按需加载；系统字体和完整回退数据库不变。补丁来源与维护边界见该目录的 `README.pop-translate.md`，实测见 [内存优化记录](memory-optimization.md)。新增字体测试使用约 7 KiB 的原创夹具，不随正式应用嵌入，可运行 `cargo test --features ui-tests --test font_loading --locked`。

## 验证记录

初次验证环境：Fedora、niri + Wayland，Rust/Cargo 1.100.0。图形链接依赖包含 `libxkbcommon-x11-devel`。开发和测试构建关闭调试信息；release 启用 thin LTO 和 strip。

### 自动化

```sh
cargo fmt --check
cargo test --no-default-features
cargo test --features ui-tests --lib -- --test-threads=1
cargo build --locked --release
```

- 30 个 Rust 核心单元测试：配置迁移和权限、路由、提示词版本、缓存、上下文、图像消息、命令、状态代次和编辑/取消。
- 5 个独立回环 HTTP 测试：401/403 不重试、取消关闭连接、部分响应失败不重放/不缓存、503 的有限重试及 JSON 回退、首响应超时仅重试一次。核心单元测试另外覆盖 SSE 的 UTF-8 字节分片和 stream_options 的 HTTP 400 回退。
- 17 个 GPUI 无头交互/布局测试及 1 个图标资源测试：四页面窄窗口、中文/emoji 输入、快捷键与焦点、模型提交、配置遮罩、原文编辑/折叠、长 Markdown、停止/清空、帮助、换行、短窗口、向上阅读时的滚动保持、分页面草稿和退出设置后焦点恢复。
- 与 Python 源码逐个核对 15 个提示词/版本常量，全部一致；Rust 内包含原缓存键算法的固定跨语言样例。
- 旧版测试：62 passed，1 skipped。通过隔离的 `uv tool run --from pytest pytest -q tests/` 运行，不新增应用的 Python 依赖。

### 本机与安装

- 实际启动 GPUI 窗口，确认 `com.translate.popup` 仍被本机 niri 规则识别为浮动窗口；检查 680×600 以及 400×300 的排版、流式文本、中文、Markdown、代码块及底栏。
- 以隔离 `--config-dir`、本地 HTTP 服务和假密钥验证翻译、解释及对话；请求不经过外部模型供应商。
- 识图入口使用临时 PATH 中的 grim/slurp 测试替身，复制仓库现有截图作为夹具，验证截图命令 → 临时附件 → GPUI 预览 → Rust 多模态请求；本地服务确认使用视觉模型且有一个图片消息。真实窗口中直接输入中文/emoji 并连续追问两次，确认三次请求均携图，且对话历史逐轮增加。此项不代表真实区域选择器或输入法候选窗已经验证。
- 首次打开对话/识图页的焦点在首帧后再次确认，避免原生窗口初始化覆盖输入框焦点。窗口关闭及无操作自动关闭后进程退出；固定状态保持打开。KDE 不可用时显示明确的降级说明。
- 使用临时 `PREFIX`、`CARGO_TARGET_DIR` 和 `--no-register` 验证安装文件、权限、URL 别名及 CLI 帮助；未覆盖用户已安装程序。
- 在临时 HOME/XDG 目录及 xdg-mime 测试替身中验证 `--register`、桌面文件、calibre 字段保留和备份；未修改用户桌面/阅读器配置。
- 二进制动态链接检查未发现 Python、GTK 或 GObject。

### 划词弹窗延迟

2026-11-30，Rust 版通过 `70c0a74` 修复了划词启动时约 2 秒的等待。默认入口在创建窗口前模拟复制、读取选区，再把读到的文本写回剪贴板。`wl-copy` 的后台进程会继续持有标准输出和标准错误的管道，即使直接子进程已退出，原实现仍会等管道关闭，直到超时才打开窗口。

`src/desktop.rs` 现在丢弃 `wl-copy` 和 `xclip` 的输出，写完文本并关闭标准输入后，只等直接子进程退出。后台进程仍可提供剪贴板内容；单次写入的 2 秒超时和 `xclip` 回退仍保留。`--text` 和 URL 入口仍绕过剪贴板。

Arch Linux / niri 主会话中，使用隔离的测试选区，从触发划词到弹窗出现的三轮中位耗时由 **2.26 秒降到 0.27 秒**；直接用 `--text` 传入文本约 **0.18 秒**。这些数字仅衡量本机弹窗出现的时间，不含模型响应，也不能代表其他桌面或重启后的冷启动表现。

回归测试验证剪贴板写入不会等待后台进程退出，并确认文本完整写入。修复版通过 `cargo fmt --check`、`cargo build --release --locked` 和 `cargo test --locked --no-default-features`（40 项测试）。

## 仍需具体环境实测的边界

- **真实输入法**：自动化覆盖 Unicode 和输入框交互，不驱动真实 Fcitx5/IBus 候选窗口。组合输入、候选框位置和真实输入法快捷键仍需人工验证。
- **截图和窗口策略**：真实 grim/slurp、Snipaste、spectacle 等流程依赖安装情况与桌面协议。应用内截图请求最小化并在结束后尝试激活；niri 等合成器可能忽略最小化。`--vision` 在创建窗口前截图，可避免弹窗遮挡。
- **置顶**：真正 keep-above 使用 KWin D-Bus；非 KDE 桌面仅保证固定后不自动退出，不承诺通用 Wayland 置顶。
- **外部服务**：未用真实密钥验证任何供应商；图像/思考和可选字段是否受支持取决于服务。
- **性能**：[性能对照报告](performance-comparison.md)记录了早期 GPU 渲染版与 GTK 的温热启动、CPU、内存及 DRM 驻留缓冲对照：Rust 弹窗更早出现，当时的常态内存和流式 CPU 开销更高。划词弹窗已在上文所述的 niri 环境中验证；其他桌面、重启后的冷启动、完整 GPU 时间及功耗仍需实测。

这些边界应在发布与平台验收时继续验证，不用模拟测试结果替代实际桌面或真实服务测试。
