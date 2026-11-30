# Arch 本机 Rust 内存与请求启动排查

测试日期：2026-11-30；分支 `feat/gpui-rust`；原始提交 `6a5e2b494224133bbdec6e63bf5273522e8ed8ce`。修复版为该提交上的未提交工作区代码。

后续已实现并复测字体按需加载，见 [内存优化记录](memory-optimization.md)。本文保留当时的排查结果及请求启动修复数据；下述“内存尚未修改”描述的是该阶段的构建。

默认划词入口的剪贴板等待问题在后续单独排查，见 [划词弹窗延迟记录](gpui-implementation.md#划词弹窗延迟)。该记录衡量从触发划词到弹窗出现的耗时；本文的请求指标衡量从进程启动到本地 API 收到请求的耗时。

**已定位主要的可避免内存增量：GPUI 预先加载整个字体族的字体文件；已修复请求必须等待窗口初始化的问题。** 本机三轮对照中，从进程启动到本地 API 收到请求的中位数由 **678.12 ms 降到 11.92 ms**，减少约 **98.24% / 666 ms**。正式产品的字体和内存行为尚未修改。

本文数据来自 AMD / NVIDIA / Arch 本机，不能与此前 [Fedora / Intel 性能对照](performance-comparison.md) 的绝对数值直接比较。详细样本见 [本次数据](benchmarks/2026-11-30-arch-investigation.json)。

## 环境和测量范围

- AMD Ryzen 5 5600，12 个逻辑核，31.27 GiB 内存，NVIDIA RTX 4060 Ti。
- Arch Linux，内核 `7.3.6-arch1-1`，niri / Wayland；CPU governor 为 `powersave`，未锁频，桌面背景任务未隔离。
- Python 3.14.10、GTK 4.24.2、rustc 1.100.0；`gpui-kit = 0.11.0`，锁定的 GPUI 实现为 `gpui-pre-* 0.3.14`，`cosmic-text 0.19.0`。
- 两版均使用相同输入、680×600 窗口、隔离的 HOME/config/cache、假密钥和回环 HTTP 服务。没有读取真实 API 配置、调用付费模型或覆盖已安装的程序。
- Rust 原版 release SHA-256：`590cb95a4808f4b5a2ae01f92b6b20d15bee67b44f1faa42f5515449a492f4f6`。
- Rust 修复版 release SHA-256：`140ac827ad60d338c662b9ad7e2b88f0ddf5c22e6b3673014d98076379f714a1`。
- 内存归因和字体对照：每场景单次诊断启动，在窗口映射后 0.5、2、4 秒读取 `/proc` 映射和 RSS/PSS/USS；**这些数字不是多轮中位数**。映射与进程总内存先后读取，可能有少量差异。
- 修复前后对照：每个场景每版预热一次，再各测三轮，随机先后顺序，共 18 次有效启动。窗口映射后立即恢复原窗口焦点，两版采用相同策略。内存先取单次静止阶段采样中位数，再取三轮中位数。
- 流式解释输入为相同的 2,494 字符 Markdown，共 156 片、每片 16 字符、间隔 30 ms。服务端收到请求后，等待窗口映射和尺寸归一再释放输出；请求到达计时仍从进程创建开始。请求提前后的缓冲与取消另有集成测试。
- 本次为温热文件/字体/图形缓存下的重复启动；没有测重启后冷启动、公网/TLS/真实模型首字延迟，或选中文字快捷键前置复制的完整耗时。

## 内存：额外开销在哪里

以下为聊天空闲页在映射后约 4 秒的单次 `/proc` 文件映射 PSS 归类，单位 MiB。按路径分类，不代表精确的堆分配调用栈。

| 映射类别 | Rust / GPUI | Python / GTK |
| --- | ---: | ---: |
| 堆和匿名映射 | 40.34 | 66.39 |
| 字体和 fontconfig 文件 | 26.52 | 1.80 |
| 可执行文件及其他共享文件 | 34.26 | 15.42 |
| NVIDIA、Mesa、LLVM、Vulkan 及图形设备映射 | 65.70 | 56.00 |
| 栈 | 0.22 | 0.11 |

相邻读取的进程总 PSS 为 Rust **167.14 MiB**、GTK **139.95 MiB**；RSS 为 256.93 / 244.72 MiB。PSS 对共享页按比例分摊，较适合这次归因；图形映射已包含在进程统计中，不能再与 PSS 相加，也不等于独立显卡专用显存。

Rust 聊天页映射了 **165 条字体/fontconfig 文件路径**，GTK 为 13 条；解释页 Rust 为 **201 条 / 34.20 MiB 字体 PSS**，GTK 字体 PSS 为 3.53 MiB。路径数包含 fontconfig 缓存，不等于字体族数量。

这次观测中 Rust 的堆和匿名映射反而较少；高总占用不能简单归因于“Rust 业务堆泄漏”。图形栈与原生可执行代码也有固定成本，字体则是已找到的主要可避免增量。

### 字体加载的代码证据

本机 `fc-match sans-serif` 返回 `Noto Sans`。`fc-list` 显示该字体族有 **72 个 face**，`Noto Sans Mono` 有 36 个，而 `Liberation Sans` 只有 4 个。

锁定依赖源码中的调用链为：

1. `gpui-pre-wgpu-0.3.14/src/cosmic_text_system.rs` 的 `PlatformTextSystem::font_id` 先调用 `load_family`，随后才调用 `find_best_match` 选择所需字重/样式。
2. 同文件的 `CosmicTextSystemState::load_family` 枚举字体数据库中该族的全部 face，对每一个调用 `font_system.get_font(...)`，并保留在加载缓存中。
3. `cosmic-text-0.19.0/src/font/system.rs` 的 `FontSystem::get_font` 缓存字体对象，并调用 `make_shared_face_data` 将字体数据映射进进程。

因此，只需要常规和加粗，也会先加载同族其他字重、宽度、斜体。系统安装了大量同族静态字体时，这个策略成本尤其明显。依赖源码可以在本机 Cargo registry 中按上述版本和路径查到；没有修改该目录。

### 只改变测试字体的因果对照

使用同一个原版 Rust 可执行文件，仅在测试进程的 PATH 中加入临时 `fc-match` 包装，让应用的那一次系统默认字体查询返回 `Liberation Sans`，其他查询仍交给系统程序。没有修改用户字体设置、正式产品源码或多语言回退列表。

| 单次诊断，映射后约 4 秒 | 默认 Noto Sans | 测试用 Liberation Sans | 减少 |
| --- | ---: | ---: | ---: |
| 聊天页总 PSS | 167.14 MiB | 142.30 MiB | 24.84 MiB |
| 解释页总 PSS | 180.95 MiB | 155.01 MiB | 25.94 MiB |
| 聊天页字体映射 PSS | 26.52 MiB | 3.12 MiB | 23.40 MiB |

这支持字体加载策略是约 25 MiB 增量的重要原因，但不表示正式版已节省这些内存。正式优化应在 GPUI 中先匹配所需 face，再按需加载，保留现有字重、宽度、Unicode 回退和界面外观；不能用更换用户字体或裁掉回退来代替修复。

短时间观测中，Rust 聊天页 PSS 在 0.5 / 2 / 4 秒为 **166.87 / 166.88 / 167.14 MiB**，解释页为 **180.80 / 180.84 / 180.95 MiB**，没有持续快速增长的迹象。四秒采样不足以排除长期泄漏；尚未做长对话循环和堆分配追踪。

## 请求：原来为什么晚发

原启动链为：打开历史数据库 → 同步 `fc-match` → GPUI 平台初始化 → 组件初始化 → GPU/窗口及控件创建 → 延后初始化页面 → 发请求。API 调用被串行放在整个界面初始化之后。

现在翻译/解释页在 API key 与源文本已就绪时，**先启动同一个后端任务，再初始化字体和窗口**。界面挂载后接管已有任务及其事件，不再重复发送。聊天、设置和截图页仍保留原启动条件。

- `Service::start` 返回拥有 Tokio 任务的 `RequestTask`；事件队列容量维持 128。该上限限制待消费的事件数量，不是完整响应的字节上限。
- UI 就绪前的缓存命中、Delta 和终态都可保留；队列满时等待消费，避免无限堆积事件。
- 关闭/停止、挂载前丢弃任务或窗口初始化失败都会释放任务所有权并取消请求；原有 generation ID 仍拒绝过期事件。
- 缓存键、成功后写入缓存、传输重试和模型选择语义不变。

### 同机原版与修复版三轮中位数

| 指标 | 原版 Rust | 修复版 Rust |
| --- | ---: | ---: |
| 启动到本地 API 收到解释请求 | **678.12 ms** | **11.92 ms** |
| 解释页窗口映射 | 676.72 ms | 666.87 ms |
| 聊天页窗口映射 | 739.36 ms | 681.91 ms |
| 缓存翻译窗口映射 | 674.75 ms | 691.34 ms |
| 聊天页 PSS | 165.26 MiB | 165.10 MiB |
| 缓存翻译 PSS | 166.60 MiB | 166.22 MiB |
| 流式解释后 PSS | 182.25 MiB | 181.65 MiB |
| 同一流式解释的应用 CPU 时间 | 510 ms | 560 ms |

请求到达的原始样本为原版 **701.63 / 678.12 / 645.90 ms**，修复版 **11.92 / 11.89 / 12.42 ms**。窗口仍约 0.67 秒出现，但网络可提前约 0.67 秒运行。正式产品内存基本未变；三轮窗口和 CPU 波动不足以宣称这些指标改善。

一次修复版详细计时如下；除 HTTP client 一项自身耗时外，阶段时间均相对 `ui::run` 入口：

| 阶段 | 累计时间 |
| --- | ---: |
| 数据库就绪并调度初始请求 | 0 ms |
| `fc-match` 完成 | 10 ms |
| GPUI 平台初始化完成 | 52 ms |
| 组件初始化完成 | 55 ms |
| 窗口构造完成 | 671 ms |

HTTP client 构建自身约 2 ms；该次进程启动至 API 收到请求为 12.53 ms，至窗口映射为 682.98 ms。窗口构造区间约 616 ms，包含图形/字体/控件准备，尚未拆出每项的独立比例；不能把全部等待都归因于约 10 ms 的外部 `fc-match`。

## 验证与复现

已通过：

```sh
cargo fmt --check
cargo test --no-default-features --locked  # 31 个单元测试、7 个 HTTP 集成测试
cargo test --features ui-tests --lib --locked  # 49 个库测试，包含 UI 检查
cargo build --release --locked
python -m py_compile scripts/benchmark_versions.py
git diff --check
```

新增测试覆盖 UI 晚挂载时的缓存事件保留、挂载前取消关闭 HTTP 连接，以及超过 128 个 Unicode 分片时的背压、完整响应和成功缓存。18 次有效基准启动均通过请求次数、完整响应和缓存断言。

在修改前保留原版 release 二进制后，可复现两份 Rust 构建的对照：

```sh
# BASELINE 指向修改前保存的 Rust release 可执行文件。
BASELINE=/tmp/pop-translate-investigation-lkdl73hp/baseline-pop-translate
cargo build --release --locked
python scripts/benchmark_versions.py \
  --baseline-binary "$BASELINE" --restore-focus --memory-maps \
  --rounds 3 --stream-rounds 3 \
  --output /tmp/pop-translate-recheck
```

需要阶段计时时增加 `--log-level pop_translate=debug`；此时仍使用隔离配置和本地模拟服务。没有 `--baseline-binary` 时，脚本仍默认对照仓库的 Python/GTK 版本。`--memory-maps` 在静止采样后保存按路径合并的映射；本报告内存诊断另外使用了映射后 0.5 / 2 / 4 秒的单次快照。

原始诊断、字体对照、逐页映射和日志保存在 `/tmp/pop-translate-investigation-lkdl73hp`，临时目录可能被系统清理。仓库中的 JSON 保留了对照元数据、全部 18 次测量的紧凑样本、各次诊断的内存分类和阶段计时；未保存体积较大的完整映射列表。

后续内存优化的明确落点是 GPUI 的 face 匹配与惰性加载。窗口初始化的进一步优化需要拆分窗口构造区间；本次完成请求与 UI 初始化并行，尚未优化窗口本身或 Markdown 刷新 CPU。
