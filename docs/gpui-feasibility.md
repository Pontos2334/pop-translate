# Pop Translate 使用 GPUI 重构的可行性评估

调研日期：2026-11-30。

> 历史调研记录：用户随后确认前后端均使用 Rust。本分支已转为 Rust + GPUI 实施，以下 Python 子进程建议不再适用。当前架构与验证以 [实施记录](gpui-implementation.md) 为准。

## 结论

技术上可行，适合先做小规模原型。建议采用 **Rust/GPUI 前端 + Python 子进程后端** 验证界面体验，再根据实测结果决定是否把业务层迁移到 Rust。

当前证据支持“功能可以找到实现路径”，尚不支持“重构后一定更快、更省内存或更容易维护”。本次完成源码审查、官方上游源码核对、后端导入隔离检查及现有自动化测试；没有编译或运行 GPUI 原型，没有测量两种界面的启动时间和资源占用。

## 现有项目的迁移边界

项目是 Python + GTK4 的独立 Linux 弹窗应用；全局快捷键由桌面环境绑定命令，calibre 通过 `pop-translate://` 协议传入文本，无须先开发宿主扩展 API。

| 部分 | 现有实现 | 采用 GPUI 后的处理 |
| --- | --- | --- |
| 界面与交互 | `ui/window.py`、`ui/chat_panel.py`、`ui/widgets.py`、`ui/setup_dialog.py` | 使用 Rust/GPUI 重写控件、布局、事件绑定；迁移交互规则 |
| 视觉样式 | `css.py`、`ui/icons/` | 颜色、字号、留白等设计参数可参考；GTK CSS 需要重写，SVG 图标可评估复用 |
| 业务与请求 | `api.py`、`translate.py`、`vision.py` | 原型阶段保留 Python 实现，封装无界面调用入口 |
| 配置与缓存 | `config.py`、`history.py` | 原型阶段复用；保留配置路径、环境变量优先级、SQLite 表结构和缓存键语义 |
| 桌面适配 | `clipboard.py`、`__main__.py` 中的截图逻辑 | 初期复用外部命令策略；截图代码需要从 GTK 入口模块抽出 |
| 启动与集成 | `__main__.py`、`url_handler.py`、`install.sh` | 保持 CLI/URL 行为，新增 GPUI 启动路径和后端生命周期管理 |

按调研时的 Python 物理行统计，生产代码共 6,388 行，其中 UI 目录与 `css.py` 共 4,615 行，约 72.2%。这个比例仅反映代码分布，不等同于工时比例；它说明迁移涉及主体界面代码。

已在独立 Python 进程中导入 `config`、`history`、`api`、`translate`、`vision`、`clipboard`，确认这些导入没有加载 `gi` 或 `gi.*`。这为保留 Python 后端提供了实际依据，但不代表已经实现或验证跨进程通信。

需要注意的耦合：

- `__main__.py` 顶层导入 GTK，截图函数也放在其中，不能直接作为无 GTK 后端入口复用。
- `url_handler.py` 直接导入当前 `__main__.main`，未来应把 URL 解析与启动分开。
- `window.py` 通过 `threading.Thread`、`GLib.idle_add`、`GLib.timeout_add` 处理流式数据、过期结果过滤及 Markdown 刷新；这些调度逻辑需要移到 GPUI 的状态与任务机制。
- 请求状态分散在主窗口和聊天面板中。迁移时应明确区分可持久的业务状态、单次请求状态和控件状态，避免逐行照搬 GTK 回调。

## GPUI 能力与对应风险

以下为所核对上游提交中的能力，不能视作已通过本项目的实机验证。[S1–S7]

| 本项目需要的能力 | 上游证据 | 本项目仍需验证 |
| --- | --- | --- |
| Linux Wayland / X11 | `gpui_platform` 提供相应特性，`gpui_linux` 有独立实现 [S1, S2] | 原生 Wayland、XWayland/X11 回退策略与发行版依赖 |
| 无边框弹窗、窗口尺寸与身份 | `WindowOptions` 有窗口装饰、尺寸、`app_id` 等参数；`WindowKind` 有不同窗口类型 [S3] | niri 浮动规则、初始焦点、拖动、缩放和多屏行为 |
| 中文输入 | Wayland 后端使用 text-input-v3；组件输入测试覆盖组合文本 [S4, S7] | 实际 Fcitx5/IBus 候选框、组合输入、光标定位和提交行为 |
| 流式 Markdown 与文本选择 | GPUI Kit 提供流式 Markdown 示例，使用 `TextViewState.push_str()` 和可选择的 `TextView` [S5, S6] | 更新时选择范围、滚动位置、长代码行和中文换行是否符合现有体验 |
| 异步更新与过期请求过滤 | 流式示例使用后台任务、通道及请求代次判断 [S5] | 停止、重试、快速切页、切模型时的状态一致性 |

GPUI Kit 是所查看的 Longbridge 组件项目当前名称，其组成包括 `gpui-component`。选择组件库时要使用其支持的同一套 GPUI 依赖；其工作区当前精确固定 GPUI 快照版本，源码中也说明不兼容快照可能导致编译失败。[S8] 应在原型中固定相互匹配的版本和 `Cargo.lock`，不要直接混用不同来源的 GPUI 类型。

GPUI 官方仍提示框架处于 1.0 之前的活跃开发阶段，版本之间可能有破坏性变更。[S1] 组件库能减少基础控件工作，但会增加版本协调和升级维护成本。

## 需要优先验证的问题

### 1. niri / Wayland 的窗口体验

当前调研环境是 niri + Wayland。现有应用使用 `com.translate.popup` 应用标识，快捷键通过启动进程打开窗口。原型应保留或明确映射此标识，实测桌面规则能否继续匹配。

必须验证：快捷键启动后焦点是否可用、窗口是否按预期浮动、再次启动是否符合当前多窗口行为、手动缩放与内容自适应是否冲突。自动定位、激活和置顶涉及合成器策略，不能只依据框架 API 的存在判断效果。

当前“固定/置顶”实现通过 KDE KWin D-Bus 脚本完成，且将置顶与自动关闭计时器联动。它不是通用 Wayland 实现，迁移到 niri 时应单独定义行为；建议把“保持打开”与“窗口层级”分为两个独立状态。

依据：`pop_translate/__main__.py:189`，`pop_translate/ui/window.py:412`、`:453`、`:2156`。

### 2. 中文输入与可选择的流式内容

输入框是聊天、原文编辑和首次配置的基础。GPUI 具备输入法接口，但上游模拟组合输入测试明确不驱动真实操作系统输入法或候选窗口。[S7] 需要使用本机实际输入法测试中文、英文、emoji、撤销与快捷键冲突。

解释页和聊天页需要在流式更新时保留滚动意图：用户已经向上阅读时不能持续拉到底部。可选择文本的存在也不等于更新期间选区自然保持。原型应验证未闭合代码块、长链接、列表、中英混排和窄窗口布局。

现有实现有 Markdown 刷新节流和滚动恢复机制，迁移时应保留这些体验约束；GPUI Kit 示例每次更新后滚到底部的演示逻辑不能原样用作产品行为。

依据：`pop_translate/ui/widgets.py:268`、`:320`，`pop_translate/ui/window.py:1634`，`pop_translate/ui/chat_panel.py:885`。

### 3. 冷启动、资源与进程退出

本工具频繁从零启动，关闭后退出。这使“首次可交互时间”比长期运行编辑器的帧率更重要。现有 UI 已使用 GTK4；采用 GPU 框架本身不能证明性能收益。

Rust 前端加 Python 子进程可能增加启动和内存成本。原型应把 UI 首次绘制、后端就绪、缓存命中出结果分别计时；网络模型首字延迟另测，避免混淆 UI 开销与服务端速度。

关闭最后一个窗口必须终止并回收本应用启动的后端、取消请求并清理临时截图。不要为加快启动默认引入永久常驻服务，这会改变现有产品行为。

### 4. 配置、缓存与现有集成兼容

保留 `~/.config/pop-translate/config.json` 的读取规则及 `history.db` 语义。缓存键包含提示词版本、模型与原文；完整 Rust 迁移时应增加跨语言对照用例，不能仅复用数据库文件名。

保留 `--text`、`--tab`、`--vision`、`-i` 以及 calibre URL 路径。URL/直接传入文本路径当前不会覆盖剪贴板，原型不能改变这一行为。截图先继续调用现有工具，避免同时重写桌面截图实现。

依据：`pop_translate/history.py:110`，`pop_translate/__main__.py:213`、`:244`，`pop_translate/url_handler.py`，`install.sh`。

## 建议架构

```text
桌面快捷键 / calibre URL / CLI
                │
                ▼
        Rust / GPUI 前端进程
        窗口、交互、文本与图片呈现
                │
        stdin/stdout，逐行 JSON
                │
                ▼
        Python 后端子进程
        API、提示词、缓存、截图与选词适配
```

原型只需一个随窗口启动、随窗口结束而回收的后端进程，不需要 HTTP 服务或监听端口。API 配置由后端按现有规则读取，避免在命令行参数、协议调试日志中传播密钥。日志走 stderr，stdout 专用于协议。

协议建议：

- 请求使用唯一 `request_id`，携带操作类型、原文/消息、模型和设置。
- 事件区分 `delta`、`reasoning`、`usage`、`cached`、`done`、`error`；由适配层转换现有 `StreamEvent`，不要求修改所有生成器接口。
- `cancel` 必须能在流式输出期间接收。采用独立读命令循环与工作任务，避免同步请求阻塞后端接收取消命令。
- 前端按 `request_id` 拒绝旧请求的迟到事件。停止显示与底层连接真正中断分别处理，测试取消后的资源释放；现有 `urllib` 阻塞读取不能仅凭设置事件就假定立即结束。
- 关闭前端时必须显式处理后端退出和回收，设置有界等待，避免网络超时导致退出长时间挂起。

与 Python/Rust 进程内绑定相比，子进程方案能减少 GIL、FFI 和双事件循环之间的耦合；它也引入协议、打包和双进程成本。这是建议先验证的迁移折中方案。

## 原型范围与后续顺序

1. **窗口与输入验证**：在临时或独立目录构建一个 GPUI 窗口，配置 app_id；验证 niri 焦点、浮动、中文输入、文本选择和关闭退出。先使用固定文本，不访问模型。
2. **翻译端到端验证**：保留 Python 后端，打通选词/`--text`、翻译流式输出、复制、停止、错误、缓存；与 GTK 版本比较启动和资源。
3. **解释与长内容验证**：加入 Markdown、原文编辑、折叠、滚动保持、窄窗口与长代码回归。
4. **聊天与识图对齐**：迁移编辑、重新生成、上下文、思考开关同步、附件预览、截图和多轮识图。
5. **替换启动与安装路径**：对齐配置向导、CLI、URL 注册及安装方式；验收通过前保留 GTK 启动路径。
6. **选择是否全 Rust**：如果双进程成本成为实际问题，再迁移 API/SSE、配置、SQLite 与桌面适配；优先保留现有协议/缓存测试语义。

原型的继续条件应是：关键输入和窗口行为正常；文本渲染体验达到现有基线；关闭无本应用残留进程；冷启动和内存成本可接受，并且 UI 体验有可观察的收益。若这些条件不成立，应先判断问题来自窗口协议、组件还是状态设计，再决定是否扩大迁移。

## 本次验证与限制

- 当前仓库的测试通过临时 `uv` 工具环境运行：`uv run --with pytest --no-project --python /usr/bin/python python -m pytest -q`。
- 结果：**62 passed, 22 skipped**。22 项原生 GTK 界面测试未显式启用；本次没有验证其实际渲染表现。
- 六个后端模块可以在不加载 PyGObject 的情况下独立导入。
- 本机有 Rust/Cargo 工具链。系统依赖和 GPU 驱动兼容性仍需要通过所选 GPUI 版本的真实构建与启动来确认；缺少某个 `pkg-config` 条目不等于缺少运行时驱动。
- 本次只新增此调研文档，没有修改产品代码、安装路径、桌面规则或用户配置。
- 没有给出性能倍数或确定工期：当前未做 GPUI 原型，缺少相应实测依据。

## 上游一手依据

核对的上游提交：

- Zed：`a36d4850f3c087bfef8a3552e2e15d72d97efdf4`（2026-11-29 UTC）。
- GPUI Kit：`b54a683a81221769fc4279a478417a5171f523e7`（2026-11-30 UTC）。

以下链接固定到核对提交，便于在后续上游变化后复查。

- [S1 GPUI 官方 README](https://github.com/zed-industries/zed/blob/a36d4850f3c087bfef8a3552e2e15d72d97efdf4/crates/gpui/README.md)：独立应用、平台后端、开发状态。
- [S2 GPUI Linux 平台清单](https://github.com/zed-industries/zed/blob/a36d4850f3c087bfef8a3552e2e15d72d97efdf4/crates/gpui_linux/Cargo.toml)：Wayland、X11 后端特性。
- [S3 GPUI 平台 API](https://github.com/zed-industries/zed/blob/a36d4850f3c087bfef8a3552e2e15d72d97efdf4/crates/gpui/src/platform.rs)：`WindowOptions`、`WindowKind`、输入法接口。
- [S4 Wayland 客户端](https://github.com/zed-industries/zed/blob/a36d4850f3c087bfef8a3552e2e15d72d97efdf4/crates/gpui_linux/src/linux/wayland/client.rs)：text-input-v3、激活和选区协议。
- [S5 GPUI Kit 流式 Markdown 示例](https://github.com/longbridge/gpui-kit/blob/b54a683a81221769fc4279a478417a5171f523e7/examples/stream-markdown/src/main.rs)：异步通道、代次过滤、Markdown 增量追加、选择与滚动。
- [S6 GPUI Kit TextView](https://github.com/longbridge/gpui-kit/blob/b54a683a81221769fc4279a478417a5171f523e7/crates/base/src/text/text_view.rs)：文本呈现与选择能力。
- [S7 组合输入测试及测试边界](https://github.com/longbridge/gpui-kit/blob/b54a683a81221769fc4279a478417a5171f523e7/crates/kit/tests/integration/input/composition.rs)：测试明确区分模拟协议与真实输入法。
- [S8 GPUI Kit 工作区依赖](https://github.com/longbridge/gpui-kit/blob/b54a683a81221769fc4279a478417a5171f523e7/Cargo.toml)：GPUI 快照精确固定与版本协调说明。
