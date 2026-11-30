# Rust 版内存优化结果

## Wayland 默认路径：峰值 RSS 低于 100 MB

2026-11-30，在 Arch Linux、niri / Wayland、RTX 4060 Ti 上，以 680×600 逻辑像素窗口测试。用已包含字体优化的 Rust release（`34a9aba`）作基线，两版每场景各预热一次，再各测三轮。下表是各组三轮的**最高**峰值：从进程启动到关窗前读取 `/proc/<pid>/status` 的 `VmHWM`，按十进制 MB 换算（1 MB = 1,000,000 字节）。

| 场景 | 基线峰值 RSS | 优化后峰值 RSS |
| --- | ---: | ---: |
| 聊天空闲 | 251.37 MB | 61.84 MB |
| 翻译命中缓存 | 251.54 MB | 63.32 MB |
| Markdown 流式解释 | 262.64 MB | 74.13 MB |
| 截图识图 | 348.88 MB | 75.56 MB |

新版全部 12 次测量均低于 100 MB，最高值比门槛低 24.44 MB。测试使用隔离配置和本地模拟 API。Markdown 场景使用 2,494 字符、156 个分片，并检查完整响应写入缓存；缓存翻译没有 HTTP 请求。识图用 2560×1600、10,468,673 字节的 PNG 替代桌面捕获，模拟服务解码图片后核对 SHA-256，确认收到原图。更完整的测量环境和逐轮数据见[基准记录](benchmarks/2026-11-30-arch-wayland-rss.json)。

- Wayland 默认由 CPU 绘制 GPUI 场景，经 `wl_shm` 显示，避免初始化 GPU 渲染器；GPUI 仍负责布局、文字和输入。补丁来源及支持范围见 [GPUI Linux 维护说明](../vendor/gpui-pre-linux/README.pop-translate.md)。
- 截图预览按目标尺寸解码；对于非交错 PNG，按行缩小。移除或重拍会释放旧预览。上传时按块编码 Base64，并保留固定的 `Content-Length`，减少大截图在请求中的内存副本。Rust 回环测试覆盖携图请求的 HTTP 400 兼容重试，并比较两次请求中的原图字节。

使用本机 niri 会话复测，`BASELINE` 指向优化前保留的 Rust release，`FIXTURE` 指向用于模拟截图的 PNG：

```sh
cargo build --release --locked
python scripts/benchmark_versions.py \
  --baseline-binary "$BASELINE" --restore-focus --log-level error \
  --scenarios chat_idle cached_translate markdown_stream vision_stream \
  --vision-fixture "$FIXTURE" --max-rss-mb 100 \
  --rounds 3 --stream-rounds 3 --idle-seconds 0.5 --settle-seconds 0.4 \
  --chunk-interval 0.01
```

门槛只验证了上述应用进程和场景。更大的窗口、更高的显示缩放和长对话可能增加占用。`POP_TRANSLATE_RENDERER=wgpu` 可恢复 Wayland 的 GPU 渲染；X11 仍用原有 GPU 渲染，两者不在本次内存验收范围内。

## 前次优化：GPUI 字体按需加载

日期：2026-11-30，Arch / niri / NVIDIA 本机。延续[前次排查](performance-investigation.md)，以下保留独立的字体加载前后对照。

**三轮中位数：聊天页 PSS 降低 16.74 MiB，缓存翻译降低 15.22 MiB，流式解释降低 20.91 MiB，约减少 9%–12%。** 系统字体、多语言回退、界面主题和图形后端保持原设置；此前的请求提前启动仍有效。

### 实现

在 `Cargo.toml` 使用 `[patch.crates-io]` 指向 `vendor/gpui-pre-wgpu`。来源是原先锁定的 `gpui-pre-wgpu 0.3.14`，保留 Apache-2.0 许可证和发布源码。没有升级、降级其他依赖，也没有修改本机 Cargo registry。

相对发布包，只修改 `src/cosmic_text_system.rs`：

- 字体族缓存改存 fontdb 的 face ID 元数据，不再先映射整个字体族。
- 沿用原有的权重/样式匹配算法及候选顺序，先匹配，再加载选中的字体；两条 matcher feature 路径都保留。
- 选中字体不能充当主字体时，尝试下一候选；保留其数据库记录，以供中文、阿拉伯文、天城文和 emoji 等回退使用。
- 显式回退仍按原顺序使用首个合格 face。OpenType features、用户回退、字体复用与 `add_fonts` 后的缓存失效语义保持。

来源、修改范围、测试方法和升级注意事项见 [依赖维护说明](../vendor/gpui-pre-wgpu/README.pop-translate.md)。这是一个约 340 KiB 的局部依赖副本；本次没有更换整个 GPUI 实现。

### 同机前后对照

基线是**已经包含请求启动修复、尚未优化字体**的 release 构建；两者都在未提交工作区上构建，基于 `6a5e2b494224133bbdec6e63bf5273522e8ed8ce`。

- 基线 SHA-256：`140ac827ad60d338c662b9ad7e2b88f0ddf5c22e6b3673014d98076379f714a1`。
- 优化版 SHA-256：`8229b95587cf5205c6a622d6a4343ed9e8d24d0e02594554fae44d82697591b2`。
- AMD Ryzen 5 5600、12 逻辑核、31.27 GiB RAM、RTX 4060 Ti；Arch Linux `7.3.6-arch1-1`、niri / Wayland。CPU 为 powersave、未锁频，未隔离桌面背景活动。
- 每场景每版先预热一次，再各测三轮，随机先后顺序，共 18 次有效启动；使用同一 680×600 窗口尺寸和相同输入。
- 隔离 HOME/config/cache，假密钥和本地模拟 API；每次启动前重置并预置相同 SQLite 数据。没有调用真实模型服务。
- 窗口映射后，以及首帧约 100 ms 后，再次恢复原窗口焦点；两版策略相同，避免测试弹窗继续接收键盘输入。
- 内存为单次静止阶段多次采样的中位数，再取三轮中位数。PSS 对共享页按比例分摊；RSS 也列出，避免混淆。
- 流式解释使用相同的 2,494 字符 Markdown、156 个分片、每片 16 字符、间隔 30 ms；收到请求后等待窗口映射和尺寸归一才释放流。

| 场景 | 基线 PSS | 优化后 PSS | 减少 | 降幅 |
| --- | ---: | ---: | ---: | ---: |
| 聊天空闲 | 164.86 MiB | 148.12 MiB | 16.74 MiB | 10.15% |
| 翻译命中缓存 | 164.79 MiB | 149.57 MiB | 15.22 MiB | 9.23% |
| Markdown 流式解释完成后 | 180.32 MiB | 159.41 MiB | 20.91 MiB | 11.60% |

| 场景 | 基线 RSS | 优化后 RSS | 基线 USS | 优化后 USS |
| --- | ---: | ---: | ---: | ---: |
| 聊天空闲 | 254.89 MiB | 237.97 MiB | 150.79 MiB | 134.14 MiB |
| 翻译命中缓存 | 255.20 MiB | 239.75 MiB | 150.29 MiB | 135.20 MiB |
| 流式解释后 | 271.51 MiB | 250.45 MiB | 165.07 MiB | 144.25 MiB |

按路径合并的字体/fontconfig 映射也明显减少，支持收益来自字体加载：

| 场景 | 基线字体相关路径数 | 优化后路径数 | 基线字体映射 PSS | 优化后字体映射 PSS |
| --- | ---: | ---: | ---: | ---: |
| 聊天空闲 | 165 | 94 | 26.48 MiB | 10.68 MiB |
| 翻译命中缓存 | 165 | 94 | 26.83 MiB | 11.10 MiB |
| 流式解释后 | 201 | 97 | 34.56 MiB | 13.67 MiB |

路径数包含 fontconfig 缓存，不等于字体族数量。映射是在静止采样完成后读取，与总 PSS 不是同一瞬间的读数。保留的字体仍包含真实使用的字体和 cosmic-text 为字形回退访问的其他字体；本次没有通过裁剪回退数据库来继续压低数字。前次换测试字体减少约 25 MiB 是诊断对照，不能当作本次产品优化的保证值。

### 启动和 CPU

| 三轮中位数 | 基线 | 优化后 |
| --- | ---: | ---: |
| 聊天页窗口映射 | 651.85 ms | 652.28 ms |
| 缓存翻译窗口映射 | 659.46 ms | 652.12 ms |
| 解释页窗口映射 | 652.80 ms | 652.26 ms |
| 启动至本地 API 收到解释请求 | 13.12 ms | 12.29 ms |
| 流式解释应用累计 CPU | 320 ms | 330 ms |

窗口出现与请求启动没有明显退化；不能用三轮小幅波动宣称启动或 CPU 有收益。请求指标仅为进程启动至回环服务收到请求，不是真实供应商首 token；窗口映射不等于所有内容已绘制完成。

### 验证

```sh
cargo test --features ui-tests --locked
# 49 个库/UI 测试 + 7 个 HTTP 集成测试 + 4 个字体回归测试，全部通过
cargo test --no-default-features --locked
# 31 个核心测试 + 7 个 HTTP 集成测试，全部通过（与上一命令有重叠）
cargo check -p gpui-pre-wgpu --locked
cargo build --release --locked
cargo fmt --check
rustfmt --edition 2024 --check vendor/gpui-pre-wgpu/src/cosmic_text_system.rs
python -m py_compile scripts/benchmark_versions.py
git diff --check
```

新增字体回归测试用约 7 KiB 的原创 TTF 夹具，验证只按需分配字体 ID、常规/粗体/斜体选择、重复请求复用、添加字体后刷新匹配、显式回退顺序，以及拒绝无 Latin 主字体后仍能回退中文/阿拉伯文/天城文/emoji。夹具不编入正式应用，生成工具也不是构建或运行依赖。

完整基准批次的 18 次测量均通过请求数量、完整响应及缓存断言。之前一次批次在第六次测量中遇到测试进程提前退出，读取 smaps 时得到 `ZombieProcess`；未见 panic 日志或 core dump，具体退出原因未确认。保留该中断批次，未纳入上表；增加首帧后的焦点恢复和异常退出码诊断后，完整重测未再发生。

### 数据、复现和限制

紧凑的完整样本、字体映射统计及元数据见 [优化数据](benchmarks/2026-11-30-arch-memory-optimization.json)。原始映射、阶段日志、基线二进制和中断批次保存在 `/tmp/pop-translate-memory-hk1jc0oc`；临时目录可能被清理。

```sh
# BASELINE 是本次优化前保留的 release；不能用已经覆盖后的路径替代。
BASELINE=/tmp/pop-translate-memory-hk1jc0oc/before-pop-translate
cargo build --release --locked
python scripts/benchmark_versions.py \
  --baseline-binary "$BASELINE" --restore-focus --memory-maps \
  --log-level pop_translate=debug --rounds 3 --stream-rounds 3 \
  --output /tmp/pop-translate-memory-recheck
```

这是本机温热启动和短文本/Markdown 场景的结果，未覆盖冷启动、所有系统字体、多小时长对话或其他驱动。图形驱动、代码映射、字形回退和实际 UI 数据仍有成本，不能据此承诺所有页面或机器固定节省 21 MiB。补丁尚未提交，也未覆盖已安装程序。
