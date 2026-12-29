# 桌面应用构建与验证记录

各节记录分别绑定至对应提交、版本与测试环境。最近一次平台验证记录见 [v2.0.2 验证记录](#v202-验证记录)，最新正式版下载见 [GitHub Releases](https://github.com/SELFEMO/privacy_watermark_codec/releases/latest)。

2026-12-25 的本地构建与离线验证见 [Linux 双架构与 AppImage](#linux-2026-12-25) 和 [Windows NSIS 双架构](#windows-nsis-2026-12-25)。历史打包与启动验收见 [Linux x64 Homebrew Cask 2.0.1](#linux-x64-homebrew-cask-201)、[Windows 1.0.3](#windows-103) 和 [macOS 1.0.3](#macos-103)。各节结论仅适用于对应的构建、样本和环境。

## 交付结果与环境

本节记录的应用发布元数据统一为 0.2.12，保留构建、依赖与密钥/数据协议必需字段。完整实现已经写入项目文件，未生成 diff / patch 文件。原有品牌、中英文、三种密钥与图片/视频入口保留。

在 macOS ARM64、macOS 27.0.1、Rust 1.95.0、Node 26.12.0 上验证。耗时为本机调试构建中已优化的核心代码的单次观测，不是所有设备的时间保证。图片标准恢复最多 10 秒，深入恢复最多 60 秒；候选耗尽可以提前返回。读取文件和无法中断的外部调用可能带来少量检查点延迟。

用户提供的 9 张水印图片全部通过完整头校验及正文认证；未加水印的原始 JPG 没有误提取出正文。另一次逐字一致性核对 9/9 通过：所有变换副本的正文与主水印图完全相同，比较只在内存中完成，不记录正文或其哈希；见 [一致性记录](validation/corpus-check.txt)。独立同步导频的独立样本没有通过恢复门槛，按计划不默认启用。

## 真实样本逐张结果

所有副本均在用户提供的同一目录，文件名为 ZQH_Momi_20250323_watermarked - 副本 (编号).png；主水印图为 ZQH_Momi_20250323_watermarked.png。原图为 ZQH_Momi_20250323.jpg。使用原有配套密钥，不更换密钥、不重新编码这些历史图片。

“头通过”表示完整头 CRC 通过；“认证通过”表示纠错后的载荷校验及 AEAD 认证通过。候选列统计诊断 API 的公开候选/进度事件，不包含内部像素相位、正文强度及纠错子集枚举，不能理解为总运算次数。旧代码没有请求内截止时间，基线诊断在进度回调达到约 10 秒时取消，因此旧失败时间可能超过 10 秒；新代码在内部循环中检查截止时间。

| 文件 | 尺寸 | 变换诊断 | 修改前秒 / 结果 | 修改后秒 | 头 | 正文认证 | 事件数前 → 后 | 内容完整性 |
| --- | --- | --- | --- | ---: | --- | --- | --- | --- |
| 副本 (2) | 2109×2812 | 裁边 | 10.638 / 预算内未成功 | 0.344 | 通过 | 通过 | 1898 → 1 | 已修改 |
| 副本 (3) | 2728×3637 | 180° 旋转 | 9.029 / 成功 | 0.453 | 通过 | 通过 | 2565 → 4 | 已修改 |
| 副本 (4) | 2728×3637 | 水平镜像 | 10.916 / 预算内未成功 | 0.519 | 通过 | 通过 | 2506 → 5 | 已修改 |
| 副本 (5) | 2728×3637 | 垂直镜像 | 11.008 / 预算内未成功 | 0.697 | 通过 | 通过 | 2506 → 8 | 已修改 |
| 副本 (6) | 2557×3410 | 约 −2.923° 旋转并裁边 | 10.001 / 预算内未成功 | 1.803 | 通过 | 通过 | 3482 → 9 | 已修改 |
| 副本 (7) | 2855×3637 | 约 2° 水平剪切及白边 | 10.001 / 预算内未成功 | 0.941 | 通过 | 通过 | 2896 → 9 | 已修改 |
| 副本 (8) | 2728×3637 | 局部遮挡 | 0.189 / 成功 | 0.159 | 通过 | 通过 | 1 → 1 | 已修改 |
| 副本 (9) | 2426×3033 | 裁边 | 2.442 / 成功 | 0.502 | 通过 | 通过 | 1 → 1 | 已修改 |
| 主水印图 | 2728×3637 | 未变换 | 0.231 / 成功 | 0.210 | 通过 | 通过 | 1 → 1 | 未发现明显修改 |

主水印图从 0.231 秒到 0.210 秒；180° 副本从 9.029 秒到 0.453 秒；两个原来预算内失败的重点样本，旋转裁边副本为 1.803 秒，剪切白边副本为 0.941 秒。全部 9 张提取耗时为 0.159–1.803 秒。

未加水印的 2728×3637 JPG 用时 7.768 秒、48 个公开候选事件，返回“未检测到通过校验的水印头”，没有返回正文，也没有把相关高分当作水印存在。原图仅参与变换诊断与测试，正式解码接口只接收待解图片及凭据。

副本 (7) 经过原图辅助诊断更符合水平剪切：横坐标含约 tan(2°) 倍的纵坐标项，而非纯相似旋转。这是此前单纯扩充旋转角度仍无法解决的设计缺口。新解码在有直线补边证据时单独恢复该模型，并报告 shearX；不宣称支持任意透视或非刚性形变。

脱敏逐文件记录：[修改前](validation/baseline.json)、[最终结果](validation/real-samples.json)。记录仅含文件名、尺寸、耗时、状态和事件数，不含私有密钥或水印正文。

## 实现要点

- 删除固定角度/倍率的强制优先入口、借用其他候选分数的路径与分数保底；精化候选去重、排除已尝试项之后才执行验证限额。
- 白边拟合保留方向和可信度；支持只有两个白角的情况，不通过先裁边丢掉偏移。联合处理旋转、内容尺度、画布、浮点平移、像素相位与正/负块原点。
- 用多个分散窗口的块周期频谱提供独立几何线索。单个密钥的公开盐可辅助评分；密码路径不需要预先知道盐，独立裁边测试通过。
- 任意像素起点直接求 Haar 方向差，不创建每块小图；请求内缓存系数观测和派生密钥。头、旧格式、正文、BCH、FFT、变换物化和镜像分支共用截止时间与取消信号。
- 相关分只用于排序和微调；完整头校验与正文认证决定成功。无头、正文损坏、凭据错误、超时和取消保持不同错误语义。
- 新编码默认使用金字塔载体加 BCH 码字交织，降低连续裁剪集中消除一个码字的风险。旧 DCT、一级 Haar、旧金字塔和现有密钥继续读取；旧应用不保证能读取新的交织配置。
- 独立周期导频通过显式配置区分，仅核心实验 API 可请求，前端默认编码不启用。输出实测 PSNR 必须严格高于 40 dB，等于 40 dB 也拒绝。
- 文件哈希流式读取，FFmpeg 资源分块还原，目录导入在后台线程执行；FFmpeg 优先读取自身进度、目录扫描回退限频。开发/构建保留增量缓存，显式清理命令保留。
- 视频正常帧仍逐帧检测，失败帧共享整段几何恢复预算；封装回读通过一次 FFmpeg 顺序解码选择去重的首、中、尾帧。
- 公共任务区独立于页签；先显示正在取消，后台退出后显示已取消。结果使用稳定索引、每页 50 条，深入恢复只更新原槽位；文件可展开、分页与逐项删除，高级参数收起。
- 窄英文布局使用单列并由外层面板滚动，避免卡片只剩标题而裁掉表单；保留缩放后的无边框窗口控制按钮。

## 自动测试与构建

| 检查 | 结果 | 范围 |
| --- | --- | --- |
| cargo test --workspace --offline -- --test-threads=2 | 113 通过、0 失败、1 可选诊断忽略 | 核心 65、图片集成 29、Tauri 19；图片攻击集约 18.60 秒 |
| npm run test:frontend | 2 通过 | 1000 条乱序及重复事件、计数、稳定槽位、单项更新及过期任务拒绝 |
| npm run build | 通过 | Vue/TypeScript 类型检查与 Vite 生产构建 |
| cargo build --workspace --offline | 通过 | macOS ARM64 原生可执行文件编译链接 |
| cargo build -p watermark-core --examples --offline | 通过 | 可复现诊断入口 |
| npm run test:ui | 通过 | Edge 无头浏览器、模拟 Tauri 桥接；下述详细交互与布局 |
| 修改文件空白检查 | 通过 | 无新增空白错误；保留原 watermark.rs 的 CRLF 风格 |

几何回归使用仓库固定密文、固定测试密钥和固定攻击参数，覆盖直角、7°、17.3°、41.7°、71.26°、137.36°、白边、放大、对称裁边、去白边、镜像组合与不整齐分辨率恢复。单元测试还验证历史 DCT / Haar 配置和严格质量门槛。未使用反复生成随机水印直到成功的重试。固定数据及哈希见 [夹具说明](crates/watermark-core/tests/fixtures/README.md)。

剩余的 ignored 项是需要外部 PWC_REAL_ATTACK_DIR 的诊断工具，不是被跳过的几何成功标准；真实用户样本已经另行逐张执行。测试并发限制为 2，避免多个带墙钟预算的几何请求争用 CPU；不将默认无限并发下的超时当成同一设备单图耗时。生产编码继续使用系统安全随机数，单元测试专用随机分支不进入生产构建。

预算/取消测试在头扫描开始后触发取消，并分别进入正文观测、BCH、FFT 和变换物化循环后触发取消。标准 10 秒 / 深入 60 秒的最大预算及不随阶段重置的截止时间有独立断言。另对独立样本 0.4° / 1.01× 组合实际执行深入恢复：约 30.533 秒后候选耗尽，仍无有效头；没有伪造成功，也没有强行等待满 60 秒。[实际深入恢复记录](validation/deep-budget.txt)。

界面测试包括 1000 条逆序结果、50 条 DOM 卡片、逐项删除与清空、跨页签任务显示、取消前后的状态、取消后迟到进度、旧任务迟到失败，以及清空导入队列后对原结果深入恢复。测试发送 135% 缩放请求，在等效 830×563 逻辑视口及更窄的 560×380 视口检查窗口按钮、单列、可滚动正文和表单可达性。它不替代各平台原生 WebView / DPI 验收。

界面截图使用模拟数据：[中文](validation/ui-zh.png)、[英文缩放](validation/ui-en-zoom.png)。

## 补充媒体攻击与视频回读

使用固定 1024×768 合成密文，所有攻击只变换同一份夹具；JPEG 由 Pillow 默认色度采样生成，视频使用本机现有 FFmpeg 二进制。详细结果：[补充记录](validation/additional-results.json)。

| 固定攻击 | 提取 / 正文认证 | 秒 | 指纹判断 |
| --- | --- | ---: | --- |
| JPEG quality 90 | 通过 | 0.034 | 未发现明显修改 |
| JPEG quality 85 | 通过 | 0.023 | 不确定 |
| 左/上/右/下裁去 13/29/32/17 像素 | 通过 | 0.141 | 已修改 |
| 左上四分之一替换为不透明黑色 | 通过 | 0.021 | 已修改 |
| 盐匹配但派生密钥错误 | 正确拒绝解密 | 0.017 | 不生成正文 |
| 5 帧 H.264 lossless / yuv444p，回读首、中、尾 | 三帧全部通过 | 0.022 / 0.022 / 0.021 | 三帧均不确定 |

视频烟雾测试验证实际 FFmpeg 封装、单次 select 抽取和核心回读，未通过 Tauri 原生界面运行完整视频批次。时间轴插入、删除、替换、重复、错序及早期取消由后端单元测试覆盖。

感知完整性与水印认证是不同结论。平滑渐变中的近乎相等亮度比较会因量化改变，可能让未攻击图的局部分区呈不确定；没有为了让测试显示完整而提高容忍阈值。成功提取不证明画面未改。

## 独立同步导频门槛

开发图片为用户原图的实验编码，独立图片为 scikit-image 官方数据集的 astronaut（512×512）；[官方数据说明](https://scikit-image.org/docs/stable/api/skimage.data.html#skimage.data.astronaut) 和 [数据来源](https://raw.githubusercontent.com/scikit-image/scikit-image/v0.24.0/skimage/data/astronaut.png)。私有开发图片及实验密钥均只留在被忽略的本地诊断目录，未加入交付文件。

导频周期为 128 像素，四个非共线分量，块内共同整数亮度偏移幅度系数 0.85；从四个窗口拟合角度/尺度和相位。开发图实测输出 PSNR 40.321149 dB，独立图 40.091498 dB。两者未变换时均能完整提取。

攻击固定为 Pillow bicubic 重采样、保持原比例扩展白画布后叠加下列内容放大。1.7° 另做白边包围盒裁边与 JPEG quality 85。始终复用最初那份密文，不为失败项重编码。这里的成功仅表示整个解码流程认证通过，不能归因于导频单独贡献。

| 攻击 | 开发图 | 独立图 |
| --- | --- | --- |
| 未变换 | 成功 0.213 秒 | 成功 0.017 秒 |
| 0.4° / 1.01× | 成功 4.770 秒 | 无有效头 2.493 秒 |
| 1.7° / 1.03× | 成功 4.955 秒 | 无有效头 3.863 秒 |
| 上项再裁白边 | 成功 4.742 秒 | 无有效头 3.876 秒 |
| 上项旋转后 JPEG 85 | 10 秒超时 | 无有效头 1.728 秒 |
| −5.6° / 1.07× | 成功 4.988 秒 | 无有效头 3.100 秒 |
| 12.8° / 1.10× | 成功 6.081 秒 | 无有效头 4.598 秒 |

质量和未变换提取通过，但独立旋转组合失败，因此启用门槛未通过，默认关闭。详细记录：[导频实验](validation/pilot-results.json)。这不是“所有旋转都已解决”的结论，尤其不能把开发样本上的改善外推到所有尺寸和纹理。

## 复现入口

先下载依赖，再使用离线命令。不要先清理整个 target，避免丢掉编译缓存。主检查：

~~~sh
cargo test --workspace --offline -- --test-threads=2
npm run test:frontend
npm run build
cargo build --workspace --offline
cargo build -p watermark-core --examples --offline
~~~

真实图片诊断仅打印阶段、耗时、文本长度和状态，不打印正文：

~~~sh
target/debug/examples/inspect_image IMAGE KEY 10
target/debug/examples/inspect_image IMAGE KEY 60
target/debug/examples/inspect_corpus SAMPLE_DIRECTORY KEY REFERENCE_WATERMARKED_IMAGE
python3 scripts/benchmark-recovery.py SAMPLE_DIRECTORY KEY --json target/diagnostics/repeated-samples.json
~~~

界面回归需要运行 Vite，另提供 Playwright 安装和浏览器；它们不是应用运行依赖。PWC_PLAYWRIGHT_ROOT 可指向含 Playwright 的 node_modules 对应 package.json 所在目录，PWC_BROWSER_EXECUTABLE 可指向本机 Chromium / Edge 可执行文件；未指定时使用普通 Node 模块解析及 Playwright 的默认 Chromium。PWC_UI_URL 默认 http://127.0.0.1:1420。

~~~sh
npm run dev
# 在另一个终端配置可选环境变量后运行：
npm run test:ui
~~~

## 能力边界与未验证范围

- 标准/深入预算是上限，水印信息已被裁切、重采样、压缩消除时可以失败。通过的固定样本不代表任意图片或任意参数都保证成功。
- 补边水平剪切恢复需要直线边界证据；不支持一般透视、局部扭曲及社交平台的所有处理链。
- 未在本次环境编译或运行 Windows、Linux、Intel Mac 包，也未生成安装包或进行签名、公证、发布。
- 浏览器模拟测试没有替代原生拖放、真实窗口操作、系统 DPI、多种 WebView 以及整段视频界面工作流的实机验证。
- 已存在的本地 FFmpeg 二进制变更原样保留，本次没有替换其内容。测试仅使用该现有二进制；macOS ARM64 的 FFmpeg 和 ffprobe 实际文件均与清单 SHA-256 匹配。
- 用户原图、水印图、变换副本及配套密钥未加入仓库；这里只保留脱敏结果记录、合成测试夹具及模拟界面截图。

## 完整交付文件

以下为本次修改或新增的完整文件，可直接打开和覆盖使用；不需要手工合并示意片段。现有 FFmpeg 二进制的先前本地变更不计入清单。

- [Cargo.lock](Cargo.lock)
- [PROJECT_OVERVIEW.md](PROJECT_OVERVIEW.md)
- [README.md](README.md)
- [README.zh-CN.md](README.zh-CN.md)
- [VALIDATION.md](VALIDATION.md)
- [crates/watermark-core/Cargo.toml](crates/watermark-core/Cargo.toml)
- [crates/watermark-core/examples/generate_fixtures.rs](crates/watermark-core/examples/generate_fixtures.rs)
- [crates/watermark-core/examples/inspect_corpus.rs](crates/watermark-core/examples/inspect_corpus.rs)
- [crates/watermark-core/examples/inspect_image.rs](crates/watermark-core/examples/inspect_image.rs)
- [crates/watermark-core/examples/sync_probe.rs](crates/watermark-core/examples/sync_probe.rs)
- [crates/watermark-core/src/bch.rs](crates/watermark-core/src/bch.rs)
- [crates/watermark-core/src/crypto.rs](crates/watermark-core/src/crypto.rs)
- [crates/watermark-core/src/dwt_qim.rs](crates/watermark-core/src/dwt_qim.rs)
- [crates/watermark-core/src/error.rs](crates/watermark-core/src/error.rs)
- [crates/watermark-core/src/lib.rs](crates/watermark-core/src/lib.rs)
- [crates/watermark-core/src/payload.rs](crates/watermark-core/src/payload.rs)
- [crates/watermark-core/src/pilot.rs](crates/watermark-core/src/pilot.rs)
- [crates/watermark-core/src/recovery.rs](crates/watermark-core/src/recovery.rs)
- [crates/watermark-core/src/spectral.rs](crates/watermark-core/src/spectral.rs)
- [crates/watermark-core/src/sync.rs](crates/watermark-core/src/sync.rs)
- [crates/watermark-core/src/watermark.rs](crates/watermark-core/src/watermark.rs)
- [crates/watermark-core/tests/fixtures/1024x768.png](crates/watermark-core/tests/fixtures/1024x768.png)
- [crates/watermark-core/tests/fixtures/1920x1080.png](crates/watermark-core/tests/fixtures/1920x1080.png)
- [crates/watermark-core/tests/fixtures/640x480.png](crates/watermark-core/tests/fixtures/640x480.png)
- [crates/watermark-core/tests/fixtures/960x1280.png](crates/watermark-core/tests/fixtures/960x1280.png)
- [crates/watermark-core/tests/fixtures/README.md](crates/watermark-core/tests/fixtures/README.md)
- [crates/watermark-core/tests/roundtrip.rs](crates/watermark-core/tests/roundtrip.rs)
- [package-lock.json](package-lock.json)
- [package.json](package.json)
- [scripts/benchmark-recovery.py](scripts/benchmark-recovery.py)
- [scripts/build-release.mjs](scripts/build-release.mjs)
- [scripts/frontend-state.test.mjs](scripts/frontend-state.test.mjs)
- [scripts/tauri-cli.mjs](scripts/tauri-cli.mjs)
- [scripts/tauri-dev.mjs](scripts/tauri-dev.mjs)
- [scripts/ui-check.mjs](scripts/ui-check.mjs)
- [src-tauri/Cargo.toml](src-tauri/Cargo.toml)
- [src-tauri/src/cancellation.rs](src-tauri/src/cancellation.rs)
- [src-tauri/src/commands.rs](src-tauri/src/commands.rs)
- [src-tauri/src/drop_paths.rs](src-tauri/src/drop_paths.rs)
- [src-tauri/src/evidence.rs](src-tauri/src/evidence.rs)
- [src-tauri/src/ffmpeg.rs](src-tauri/src/ffmpeg.rs)
- [src-tauri/src/models.rs](src-tauri/src/models.rs)
- [src-tauri/src/video.rs](src-tauri/src/video.rs)
- [src-tauri/tauri.conf.json](src-tauri/tauri.conf.json)
- [src/App.vue](src/App.vue)
- [src/components/ImportedFiles.vue](src/components/ImportedFiles.vue)
- [src/components/ResultPager.vue](src/components/ResultPager.vue)
- [src/components/TaskProgressPanel.vue](src/components/TaskProgressPanel.vue)
- [src/styles.css](src/styles.css)
- [src/taskState.ts](src/taskState.ts)
- [src/types.ts](src/types.ts)
- [validation/additional-results.json](validation/additional-results.json)
- [validation/baseline.json](validation/baseline.json)
- [validation/corpus-check.txt](validation/corpus-check.txt)
- [validation/deep-budget.txt](validation/deep-budget.txt)
- [validation/pilot-results.json](validation/pilot-results.json)
- [validation/real-samples.json](validation/real-samples.json)
- [validation/ui-en-zoom.png](validation/ui-en-zoom.png)
- [validation/ui-zh.png](validation/ui-zh.png)


## Windows 构建入口验证（2026-10-23）

本节记录本次 Windows 构建修复，应用发布元数据统一为 0.2.13。前述 macOS、算法与媒体样本记录作为历史验证保留，不视为本轮重新执行。

原始 npm 日志的参数包含字面量 clean;，镜像地址也带尾随分号。错误发生在 npm 查找脚本时，尚未执行现有清理逻辑。新增 desktop:build:clean 和 desktop:dev:clean，通过 Node 直接启动 npm_execpath 指向的 npm CLI，按参数数组依次执行完整清理、npmmirror 安装和原有桌面入口；前一步失败即停止并保留退出码。预览模式不执行这些步骤，额外分隔符之后的参数归目标命令所有。

本机环境：Windows x64（系统内核 10.0.26300）、Node 22.18.0、npm 11.21.1、Cargo 1.96.1，使用本机 MSVC 工具链。实际检查结果：

- npm run test:workflow：12 项通过。覆盖开发/构建顺序、三阶段失败停止与退出码、中文及空格路径、特殊字符参数、环境继承、缺失或无效 npm CLI、预览无副作用、真实子进程启动错误，以及 SIGINT / SIGTERM 处理与后代进程退出。信号用隔离父进程触发同一处理器验证，不宣称手动进行控制台按键验收。
- npm run test:frontend：2 项通过，保留乱序事件、重试槽位与过期任务检查。
- npm run build：在完整流程内通过 Vue/TypeScript 检查与 Vite 生产构建。
- CMD 和 PowerShell 的 npm run desktop:build:clean -- --dry-run：通过。Windows PowerShell 的本机执行策略阻止 npm.ps1，使用 npm.cmd run desktop:build:clean -- --dry-run 通过；未修改系统执行策略。
- cargo metadata --offline --locked --no-deps --format-version 1：通过，两个工作区包均为目标应用版本。
- npm run desktop:build:clean：最终完整执行成功，退出码为 0；确实执行了全量清理、镜像安装、前端构建、Rust 原生编译、NSIS 打包和规范命名产物复制。Rust release 编译输出记录为 2 分 09 秒，此数值不包含安装、前端构建和 NSIS 打包耗时。
- 六个清单/锁文件中的八处自有版本值一致；npm 第三方锁定条目、依赖声明，以及 Cargo 锁文件中的第三方包内容均无变化。
- 构建结束后 Tauri 配置逐字节核对通过，仅保留批准的应用版本更新。FFmpeg 二进制路径及哈希未变；生成清单中的平台信息保留在构建输出，源码清单已恢复到构建前内容。

首次受限环境构建在访问 crates.io 时失败，本地离线缓存缺少 rustfft。补齐 Cargo.lock 锁定的依赖并允许必要打包工具下载后，从完整清理入口重新执行成功。没有以网络失败代替构建通过，也没有调整依赖版本来规避问题。

当时生成的 Windows x64 NSIS 安装包位于 `release/privacy-watermark-codec-windows-x64.exe`，文件大小 169,479,760 字节，SHA-256：37A9BD873C2A55AD64F0DD1B8E0B0460AFA25D864024E37FD1335C74A54EA103。原生程序及安装包的 ProductVersion 和 FileVersion 均实测为目标应用版本。`release/` 是被 Git 忽略的本地输出目录。后续构建会复用该文件名，以上摘要仅对应当时的产物。

本轮验收覆盖编译和打包，没有安装或启动应用，也没有重新执行此前媒体样本、全平台原生界面或算法攻击回归。

完整修改文件均已写入原路径，可直接打开并覆盖使用：

- [npm 清单](package.json)
- [npm 锁文件](package-lock.json)
- [Cargo 锁文件](Cargo.lock)
- [桌面包清单](src-tauri/Cargo.toml)
- [核心库清单](crates/watermark-core/Cargo.toml)
- [Tauri 配置](src-tauri/tauri.conf.json)
- [统一桌面工作流完整源码](scripts/desktop-workflow.mjs)
- [工作流回归测试完整源码](scripts/desktop-workflow.test.mjs)
- [英文说明](README.md)
- [中文说明](README.zh-CN.md)
- [开发工作流技能](.cursor/skills/pwc-dev-workflow/SKILL.md)
- [本验证记录](VALIDATION.md)

## macOS 1.0.3

2026-12-12，在 Apple Silicon 主机（macOS 27.2.1）上对根仓库提交 `d16db43` 执行了一次离线双架构构建。命令退出码为 `0`。

```sh
CARGO_NET_OFFLINE=true npm_config_offline=true npm run desktop:build:macos:all
```

两个目标均通过前端类型检查、Vite 生产构建和 Rust release 编译。构建脚本先生成 ARM64 产物，再保留第一组产物并生成 x64 版。下表中的文件均位于本机 `release/`，大小只对应本次生成的镜像。

| 目标 | APP 与 DMG 的文件名前缀 | DMG 大小（字节） | Finder 显示的镜像内应用 | 启动结果 |
| --- | --- | ---: | --- | --- |
| `aarch64-apple-darwin` | `privacy-watermark-codec-macos-arm64` | 94,247,661 | Apple Silicon，1.0.3 | 原生启动通过 |
| `x86_64-apple-darwin` | `privacy-watermark-codec-macos-x64` | 92,008,782 | Intel，1.0.3 | 在同一台 Apple Silicon 主机上通过 Rosetta 启动 |

分别挂载两个 DMG，核对 Finder 中的应用类型、版本和来源镜像后，直接打开卷内的 `Privacy Watermark Codec.app`。切换架构前已确认上一实例退出并弹出镜像。

- 两份安装窗口均显示应用图标、指向 Applications 的箭头和完整的中英文拖拽提示。
- 两个版本均从 `tauri://localhost` 加载编码页，左上角 B2 标识、窗口圆角和右上角自定义控件可见。均观察到最大化与还原状态切换，并通过关闭按钮退出。

本轮未在 Intel Mac 真机上运行，未将应用复制到 Applications，也未复测媒体编解码、签名公证、在线分发或 Homebrew 安装。

## Windows 1.0.3

2026-12-12，在 Windows x64（10.0.26300.10248）上对提交 `abc52ec` 执行 NSIS 和 MSI 打包。使用 Node.js 22.18.0、npm 11.21.1 和 Cargo 1.96.1。两个包内的程序均通过启动、编码页和窗口操作验收。

```cmd
set "CARGO_NET_OFFLINE=true"
set "npm_config_offline=true"
npm.cmd run tauri:build:windows:all -- --keep-release
```

首次在沙盒中启动 `makensis.exe` 时遇到 Windows 系统 DLL 重定位错误 623，构建退出码为 `1`。在本机重试同一命令，两个目标均通过前端类型检查、Vite 生产构建和 Rust release 编译，打包命令退出码为 `0`。Cargo 和 npm 使用离线模式，Tauri 在 MSI 打包阶段另行下载并校验了 WiX 工具包。

| 本机 release 目录中的安装包 | 大小（字节） | SHA-256 |
| --- | ---: | --- |
| `privacy-watermark-codec-windows-x64.exe`（NSIS） | 169,716,017 | `3d961ff93f175bce6de44570555ed9dbdfedee5305817bca994df112b8cff845` |
| `privacy-watermark-codec-windows-x64.msi`（WiX，简体中文） | 170,176,512 | `267cbec8cbf59b2101a07d8438d06c8d2754612849287b2ad1b0514be8099d4d` |

使用 7-Zip 提取 NSIS 包内的程序和资源，使用 Windows Installer 的 `msiexec /a` 将 MSI 提取到另一目录。MSI 日志中的产品版本为 `1.0.3`。分别启动两份 `privacy-watermark-codec.exe`，按进程路径确认来源，待上一实例退出后再启动下一份。

- 两个窗口均从 `http://tauri.localhost/` 加载中文编码页。Windows 辅助功能树中可见“选择图片或视频”、水印文本输入框和“开始编码”按钮，未选择文件时按钮处于禁用状态。
- 分别点击自定义窗口按钮，均观察到“最大化 → 还原窗口 → 最大化”的状态变化。点击关闭后窗口消失，两个进程的退出码均为 `0`。

本轮覆盖 x64 包内程序的启动及窗口交互。未执行安装向导、系统注册、升级或卸载，也未复测 ARM64、媒体编解码或签名。

## Linux x64 Homebrew Cask 2.0.1

2026-12-25，在 Ubuntu 26.04.1 LTS（x86_64、GNOME）上使用 Homebrew 7.0.22，完成了 [2.0.1 正式版](https://github.com/SELFEMO/privacy_watermark_codec/releases/tag/release-v2.0.1) 的 Cask 安装、桌面启动、诊断和正常关闭。测试使用 [Tap 提交 `e9c49b1` 的配方](https://github.com/SELFEMO/homebrew-tap/blob/e9c49b195ed8fcc54483a23da0bf9c053b81213d/Casks/privacy-watermark-codec.rb)。该发行包包含三项媒体工具。后续源码构建改用自编译的 `ffmpeg` 和 `ffprobe`，本记录只覆盖上述发行包。

### 安装与桌面入口

先通过 `brew fetch --cask selfemo/tap/privacy-watermark-codec` 下载并校验发行附件。APT 预检仅列出原有的 `privacy-watermark-codec`。随后通过 Ubuntu PackageKit 卸载系统 DEB，保留用户数据，确认原有程序和系统桌面入口已移除，再以普通用户执行以下命令。

```bash
brew install --cask selfemo/tap/privacy-watermark-codec
brew list --cask --versions privacy-watermark-codec
desktop-file-validate ~/.local/share/applications/com.privacywatermark.codec.desktop
gtk-launch com.privacywatermark.codec
```

| 检查项 | 实机结果 |
| --- | --- |
| 下载附件 | `privacy-watermark-codec-linux-x64.deb`，包头为 `2.0.1 amd64`，SHA-256 为 `a2d0cf3dd02197c0c2b1d8417db6475836ebbf0ad0f7a8a6e0f21ce018ade455`，与配方一致 |
| 安装 | 安装命令退出码为 `0`，Homebrew 列出 `privacy-watermark-codec 2.0.1`。本机内核提供 Landlock ABI 8，Homebrew 提示完整网络限制需要 ABI 10，并应用了内核支持的限制 |
| 桌面入口 | `desktop-file-validate` 退出码为 `0`，GIO 可列出该应用。GTK 成功加载 512 × 512 PNG，文件摘要与项目图标一致 |
| 启动与关闭 | 从源码目录 `src-tauri/` 通过桌面入口启动。进程来自 Cask 目录下的 `usr/bin/privacy-watermark-codec`，点击关闭后正常退出 |

### FFmpeg 诊断

本机 Cask 根目录为 `/home/linuxbrew/.linuxbrew/Caskroom/privacy-watermark-codec/2.0.1/`。通过 AT-SPI 打开实际应用的「诊断」页，页面显示「运行时可用」和 `linux_x64`。`strace` 记录显示，应用读取该根目录下的 `usr/lib/Privacy Watermark Codec/vendor/ffmpeg/manifest.json`，执行同目录 `linux_x64/` 下的三个工具。未观察到从源码、当前工作目录或系统 `PATH` 加载 FFmpeg。

三个工具均报告版本 `n8.1.2-3-gdba917bab5-20260629`，清单的许可分类为 `GPL-3.0-or-later-build-check-required`。逐项核对结果如下，清单、诊断页的期望值与实际值、独立计算的文件摘要均一致。

| 工具 | SHA-256 |
| --- | --- |
| `ffmpeg` | `ebec41de068a0af37ec5ce5537a4948e2aec4d344388b342a1a01abcea8d82c6` |
| `ffprobe` | `1482ecc11ac3cfff28f8ddc6d7ce3384693678f251b1a261979382d87abf39c2` |
| `ffplay` | `3e3bbfb590514302dedc64ebe8cbb887710345f71b80cca7cb6827c0e418c06d` |

本轮未验证 Linux ARM64 真机、跨版本升级、Cask 卸载或实际媒体编解码。图标检查覆盖桌面入口和 GTK 加载，未单独目视检查 GNOME Dock 渲染。

## Windows NSIS 2026-12-25

**Windows x64 安装版通过离线实机验证。ARM64 在同一台 x64 主机上交叉构建，仅通过静态验证。** ARM64 真机的安装、启动、媒体处理和 `.key` 权限均未验证。

本次构建基于 `main` 的 `38e4a38`（含 `8c4ea1f`），并包含当时尚未提交的 [Windows 密钥权限修复](crates/watermark-core/src/keyfile.rs) 和 [npm 依赖更新](package-lock.json)。应用版本号仍为 2.0.1。下表的大小和摘要仅标识这两份本地安装包，已发布的 2.0.1 安装包及历史验收结论保持不变。

### 构建与产物

在 Windows 11 x64（10.0.26300.10253）上使用 Node.js 22.18.0、npm 11.21.1、Cargo 1.96.1 和 MSVC 工具链，通过 `cmd.exe` 依次执行以下命令，退出码均为 `0`。

```cmd
npm ci
npm run desktop:build:windows:all
```

更新锁文件后，`npm audit` 和本次 `npm ci` 均报告 0 个漏洞。两个目标均通过前端类型检查、Vite 7.3.8 生产构建和 Rust release 编译。包内主程序嵌入的 JavaScript 解压后均与本次 `dist` 中的 Vue 3.5.42 前端产物逐字节一致。

| 本地 `release/` 中的 NSIS 安装包 | 大小（字节） | SHA-256 |
| --- | ---: | --- |
| `privacy-watermark-codec-windows-x64.exe` | 30,508,529 | `15e414d5cbf04a1215a6e07afcfd71f1b1671526a4f4bba3cbe79c76d9a8a6d1` |
| `privacy-watermark-codec-windows-arm64.exe` | 26,779,072 | `6dbec6c288ad25766f8a52784bacf2ba1fda01e780eee473d17526d46b681581` |

### x64 与 ARM64 包内文件核验

使用 7-Zip 分别解包。两个 NSIS 启动程序均为 x86（`0x014C`），下表按包内各可执行文件的 PE 头判定架构。两份主程序均包含新的 `(R,D)` 权限参数及原有的 `/inheritance:r` 和 `/grant:r`。

| 目标 | 包内文件 | PE Machine | SHA-256 |
| --- | --- | --- | --- |
| x64 | `privacy-watermark-codec.exe` | `0x8664` | `b0080d641a88cfe1cb36726ea1c2007780965385516a6d9577f07044d28f2bb2` |
| x64 | `ffmpeg.exe` | `0x8664` | `eda76b464f74bc0daff3aab98351656bae463527d2be23aa5e0acfaa9cc3a230` |
| x64 | `ffprobe.exe` | `0x8664` | `f85f3ac0e55e986cbe884101a43f5b851544350cbb066a159c7405a8190cc2e5` |
| ARM64 | `privacy-watermark-codec.exe` | `0xAA64` | `03c8143f609dfae56dc1b57bdd035651d81f916847e19c5578661d7627cdbd3c` |
| ARM64 | `ffmpeg.exe` | `0xAA64` | `a5c0a3a0b5a80285e019459bc1a37b753b63170e75ed8ee20171a1c9d1ea3bab` |
| ARM64 | `ffprobe.exe` | `0xAA64` | `b34161a039505355fa57a530c9406cd2213b563c6a78b8aad6bcc7b87fb3c84b` |

两个安装包随附的媒体工具仅有项目自编译的 `ffmpeg.exe` 和 `ffprobe.exe`（FFmpeg 8.1.4，GPL-3.0-or-later），均不含 `ffplay.exe`。各包的 `vendor/ffmpeg/manifest.json` 仅列出对应目标。工具摘要与目标清单、分发记录和 Git LFS 原件一致，每包的 15 份许可文件均与仓库一致。

[完整对应源码归档](src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz) 保存在安装包外，大小为 195,569,352 字节，SHA-256 为 `b79323b50bdaea7a09047585ceda34dd264ff9b63cc8a139c83acdfd2e367bae`，与两份清单一致。归档内 47 个文件核对通过，其中 8 份上游源码归档与[锁定摘要](scripts/ffmpeg/sources.lock.json)一致。本轮未核验线上 Release 附件。

### x64 安装版离线实机验证

在已安装 WebView2 的主机上，将上表中的 x64 NSIS 安装到独立目录。安装程序退出码为 `0`，主程序和 24 个资源文件均与解包结果逐字节一致。原安装版的程序、媒体工具、注册项和快捷方式均已核对并保留。

离线条件仅用于应用运行阶段。清空应用进程的 `PATH` 后，`where.exe` 找不到 `ffmpeg.exe` 或 `ffprobe.exe`。WebView2 使用无服务监听的回环代理，并限制外部域名解析。主机网络保持开启，对应用及其子进程的 1,489 次连接采样未观察到非回环远端连接。采样无法排除两次采样之间的短暂连接。

「诊断」页显示「运行时可用」和 `windows_x64`。`ffmpeg.exe` 和 `ffprobe.exe` 的实际路径均位于安装目录下的 `vendor/ffmpeg/windows_x64/`，版本均为 8.1.4。页面显示的预期摘要和本机文件摘要均与上表一致，许可证及源码包信息也与包内清单相符。观察到的 9 次媒体工具调用均来自该目录，工具进程的 `PATH` 均为空。

使用内置工具生成一段 1920 × 1080、8 帧/秒、1.5 秒的 H.264 视频，含 AAC 音轨。通过安装版界面选择独立密钥模式编码。成品 12 帧全部通过逐帧回读，最低 RGB PSNR 出现在第 10 帧，实测约 40.000499 dB，界面保留两位小数显示 40.00 dB。帧时间戳、时长和 AAC 音轨均与输入一致，证据清单签名及输入、成品、密钥文件摘要均核对通过。

从成品副本中删除原始第 6 帧，其余 11 帧的 RGB 摘要按顺序与成品对应帧一致，音轨未变。使用同一份新生成的 `.key` 在安装版中解码两份视频。

| 样片 | 有效帧 / 实际帧 | 声明总帧 | 水印正文 | 完整性检测 |
| --- | ---: | ---: | --- | --- |
| 完整成品 | 12/12 | 12 | 与输入一致 | 未发现明显篡改，各类异常帧计数均为 0 |
| 删帧副本 | 11/11 | 12 | 与输入一致 | 检测到修改，部分恢复。删除 1 帧，准确定位到原始第 6 帧 |

### x64 新生成的密钥文件权限

- 解码前后保存的访问控制列表（DACL）逐字节一致。继承已禁用，唯一的允许项对应当前登录用户的 SID。权限掩码为 `0x130089`，在原读取权限 `0x120089` 上仅增加删除权 `0x10000`。
- 当前用户可读取密钥并完成解码。尝试以写入或追加方式打开密钥均被拒绝。其他账户的权限按 DACL 核对，未切换账户实测。
- 应用仍在运行时，使用 `del` 直接删除这份 `.key` 成功，全程未修改权限或强制删除。应用正常退出后再次确认文件不存在。该结果仅覆盖本次新生成的独立密钥，未改动已有密钥。

## Linux 2026-12-25

**x64 在 Ubuntu 26.04.1 实机运行，ARM64 仅在该主机交叉构建并静态检查。** 基线为 `main` 的 `89be4ce`，包含 `8c4ea1f`，另有本轮未提交的 Linux 打包和启动修复。下列文件仍标为 2.0.1，摘要只对应这次本地构建。本机已有的 Homebrew 主程序、媒体清单和三项工具的 SHA-256 在验证前后一致。未改动已发布的安装包。

### 构建和包内文件

使用 Node.js 24.19.0、npm 12.0.2、Cargo 1.96.1。按[构建指南](LINUX_BUILD.zh-CN.md)运行以下命令，退出码均为 `0`。`npm ci` 报告 0 个漏洞。依赖准备和首次获取打包工具需要联网。

```bash
npm ci
npm run desktop:build:linux:all
npm run tauri:build:linux:appimage -- --keep-release
```

| 本地安装包 | 字节数 | SHA-256 |
| --- | ---: | --- |
| `privacy-watermark-codec-linux-x64.deb` | 31,716,846 | `c83884549c767752373e0d5966e3bb55007e27ce25ab6d4311300d375eb3db56` |
| `privacy-watermark-codec-linux-x64.rpm` | 31,661,533 | `8d9093c6ff5799676acbd71f5f14e0343d81d77f62d7d81320491c1b1b8bf844` |
| `privacy-watermark-codec-linux-x64.AppImage` | 222,386,680 | `07ae03540cf362cc679d85874d2d02aec545f7dca31fed1a128d6e8eac83370a` |
| `privacy-watermark-codec-linux-arm64.deb` | 29,020,282 | `6b63950aefd432be58cc30572489c489aa5cc8790c546394be872ccab0246275` |
| `privacy-watermark-codec-linux-arm64.rpm` | 28,963,600 | `49e8df0f3aac1907667fc8e8b07bc6f583011c21a45f363dae2f4721567f4921` |

- 用 `dpkg-deb`、`rpm2cpio` 和 `--appimage-extract` 解包。包头、主程序和媒体工具的架构一致。主程序动态链接，两项媒体工具均为静态 ELF。五个包均未包含 `ffplay`。AppImage 中的 `.pwcbin` 先独立还原，再核对 ELF 和摘要。
- 主程序和核心库统一声明 [Apache-2.0](LICENSE)，RPM 许可字段和 AppStream 声明一致。DEB 的 `/usr/share/doc/privacy-watermark-codec/copyright` 和 RPM、AppImage 的 `/usr/share/licenses/privacy-watermark-codec/LICENSE` 均与仓库原文一致，权限为 `0644`。
- 每包的 FFmpeg 8.1.4 工具摘要与目标清单、分发记录和 Git LFS 原件一致。11 份许可材料均与仓库一致，工具许可为 GPL-3.0-or-later。[独立源码包](src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz) 的 SHA-256 为 `b79323b50bdaea7a09047585ceda34dd264ff9b63cc8a139c83acdfd2e367bae`。内部 8 个上游归档及 39 个项目文件均已核对。
- [Ubuntu GTK 3.24.52](https://packages.ubuntu.com/source/resolute/gtk%2B3.0) 的源码、发行版补丁包、`.dsc` 和无障碍补丁均通过哈希检查。`dpkg-source` 使用[项目内的上传者公钥](scripts/gtk-3.24.52-0ubuntu1.asc)强制验签成功。重新编译的 GTK 库与打包缓存逐字节相同。最终 AppImage 的 716 个 ELF 文件均为 x86-64，GIO 模块目录为 `$APPDIR/usr/lib/gio/modules`，启动脚本未引用构建机目录。

### x64 离线运行

在本机独立的挂载、网络和用户命名空间中，使用 Xvfb、独立 D-Bus 会话和 AT-SPI 操作实际 GTK/WebKitGTK 窗口。屏蔽系统媒体命令、Homebrew 和源码中的 FFmpeg，入口进程的 `PATH` 为空。用 `/proc/<pid>/exe` 的 SHA-256 识别新程序，使用 `strace` 核对工具执行路径。跟踪记录中没有应用及其子进程发起的 IPv4 或 IPv6 连接尝试。

| 运行方式 | 实测范围 |
| --- | --- |
| DEB | 通过独立 dpkg 数据库安装，普通用户可打开 GTK 目录选择器并完成离线处理。 |
| RPM | 用 `alien` 转换后安装，主程序及整个 FFmpeg 资源目录与 RPM 原件逐字节一致，目录选择和视频处理通过。未在原生 RPM 发行版验证。 |
| AppImage 解包 | 使用 `--appimage-extract-and-run`，无需 FUSE。文件选择器可用，工具还原在临时可执行文件旁的数据目录中。 |
| AppImage 挂载 | 保留官方 Type 2 运行时，传入 `FUSERMOUNT_PROG=/usr/bin/fusermount3`，确认 FUSE 只读挂载。视频处理使用用户数据缓存。 |

安装版只执行 `/usr/lib/Privacy Watermark Codec/vendor/ffmpeg/linux_x64/` 下的工具。只读挂载版使用 `~/.local/share/privacy-watermark-codec/PrivacyWatermarkCodecData/ffmpeg-cache/linux_x64/`。重启后两个缓存文件的 inode 和时间戳不变。只改动临时缓存中的 `ffprobe` 后，应用只重新读取 `ffprobe.pwcbin`，恢复出的哈希与原件一致。

挂载验证环境中，给整个进程树保留命名空间挂载能力会触发 `bwrap` 拒绝启动。直接启动镜像时通过拖放选择目录。另用 `--appimage-mount` 将挂载和界面分开，普通用户从空 `PATH` 执行挂载点的 `AppRun` 后，GTK 文件选择器成功选定目录。GTK 沙箱保持启用。本次未覆盖普通桌面会话的 FUSE 授权流程。

### 视频样本

使用新包内的工具生成 1280 × 720、10 帧/秒、1 秒的 H.264 视频，带 AAC 音轨。四种运行方式均从界面使用独立密钥编码，最低帧 PSNR 分别为 41.23 dB、41.32 dB、41.24 dB、41.32 dB（按上表顺序）。成品的帧时间戳、时长和音轨与输入一致。输入、成品和密钥的 SHA-256 以及证据清单的持钥认证值均独立核对通过。

| 样片 | 有效帧 / 实际帧 | 声明总帧 | 水印正文 | 完整性结果 |
| --- | ---: | ---: | --- | --- |
| 完整成品 | 10/10 | 10 | 与输入一致 | 未发现明显篡改，异常帧计数均为 0 |
| 删除原始第 4 帧的副本 | 9/9 | 10 | 与输入一致 | 检测到修改，部分恢复，定位到原始第 4 帧 |

删帧副本的其余 9 帧与成品对应帧的 RGB 摘要逐帧一致，音轨不变。结论仅覆盖上述样本。ARM64 安装、启动、媒体处理和 AppImage 构建均未在 ARM64 真机上验证。

## v2.0.2 验证记录

**2026-12-26 · 待发布**。本节对应[提交 `90b1a31`](https://github.com/SELFEMO/privacy_watermark_codec/commit/90b1a31db054966673ab39d1e95436ad8d13b2fb) 的代码。Windows 和 Linux 的 x64 真机验证由项目维护者确认。macOS 的两份 DMG 在版本修改后于本地生成，修改内容随后提交为 `90b1a31`。下列摘要只标识本次本地产物。

| 目标 | 已有证据 | 验证范围 |
| --- | --- | --- |
| Windows x64 | 维护者确认已在真机验证 v2.0.2。 | 本次确认覆盖 x64，未附新版安装包摘要或逐项日志。 |
| Linux x64 | 维护者确认已在真机验证 v2.0.2。 | 本次确认覆盖 x64，未按 DEB、RPM 和 AppImage 分别记录。 |
| Windows / Linux ARM64 | 六目标资源检查覆盖了这两个目标。 | 12 月 25 日的交叉构建与静态检查见 [Windows](#windows-nsis-2026-12-25) 和 [Linux](#linux-2026-12-25)。尚无 v2.0.2 的 ARM64 真机记录。 |
| macOS ARM64 | APP 和 DMG 校验通过，挂载镜像中的两项工具完成本地视频写入和探测。 | 仅运行包内工具，未对图形界面执行完整水印流程。 |
| macOS Intel x64 | APP 和 DMG 校验通过，包内可执行文件包含 x86_64 架构。 | 未在 Intel Mac 真机运行。 |

### macOS 双架构安装包

在 Apple 芯片 Mac、macOS 27.3 上执行 `npm run desktop:build:macos:all`，退出码为 `0`。两份 APP 与只读挂载的 DMG 内应用均显示 `2.0.2`，各自的主程序和媒体清单与对应的独立 APP 一致。应用采用临时签名，通过本地验签，未进行 Apple 公证。

| 本地 DMG | 字节数 | SHA-256 |
| --- | ---: | --- |
| `privacy-watermark-codec-macos-arm64.dmg` | 33,603,584 | `7f99de7c04202529e70569f0f3131adac1e353f39a14ad936fc86baa3477b575` |
| `privacy-watermark-codec-macos-x64.dmg` | 37,245,440 | `c397bc8f36c46d87475c3110672efb24799a1c4f1cec1fce29454de56f314f28` |

- 只读挂载后核对了中英文背景、卷图标及其自定义标记、指向 `/Applications` 的链接和 660 × 400 的窗口布局。应用与 Applications 图标坐标分别为 `(180, 132)` 和 `(480, 132)`。
- `Contents/Resources/LICENSE` 与[项目 Apache-2.0 许可](LICENSE)逐字节相同。`Contents/Resources/vendor/ffmpeg/` 下仅包含目标架构的 `ffmpeg` 和 `ffprobe` 两项工具。核对了 9 份许可材料、工具原件与运行时摘要、构建记录和源码归档摘要。包内无 `ffplay` 或源码压缩包。
- 在 ARM64 镜像上，清空子进程的 `PATH` 后直接调用包内 `ffmpeg`，以 `libx264rgb`、`-crf 0`、`rgb24` 生成 H.264 视频。包内 `ffprobe` 读到 96 × 64、3 帧。工具协议列表未启用 HTTP、HTTPS、TCP 或 UDP。

### 六个目标的 FFmpeg 分发材料

Windows、Linux、macOS 各两种架构的严格清单检查均通过。核对了 12 个 FFmpeg 8.1.4 工具原件及其 Git LFS 摘要。各目标的媒体许可材料分别为 Windows 15 份、Linux 11 份、macOS 9 份，合计去重后 17 份。Windows 的项目许可映射指向安装根目录 `LICENSE`，与媒体工具许可分开。

[自编译工具的对应源码包](src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz)共 195,569,352 字节。8 份上游源码归档与 39 份项目文件均已逐项核对，SHA-256 与 [bundle.json](src-tauri/vendor/ffmpeg/source/bundle.json) 一致。

```text
b79323b50bdaea7a09047585ceda34dd264ff9b63cc8a139c83acdfd2e367bae
```

该归档对应自编译媒体工具。已发布的 v2.0.1 使用第三方构建，见[历史来源记录](src-tauri/vendor/ffmpeg/history/v2.0.1/README.md)。AppImage 额外携带的 GTK 与 GStreamer 等组件应按实际随包清单单独核对。

## Windows 2.0.1 早期双架构静态验证（含 `ffplay`）

下表摘自[原中文 README](https://github.com/SELFEMO/privacy_watermark_codec/blob/95b1d319d43eada79b0999b00df2753171eb162e/README.zh-CN.md#L403-L408)，对应的[英文记录](https://github.com/SELFEMO/privacy_watermark_codec/blob/95b1d319d43eada79b0999b00df2753171eb162e/README.md#L404-L409)记载了同一批 Windows NSIS 构建的验证范围。

| 平台 | 早期构建 | 含 `ffplay` 的安装包验证记录 |
| --- | --- | --- |
| Windows x64 | 2.0.1 NSIS 在 Windows 11 x64 上构建通过 | 开发版主窗口显示正常。静态检查确认包内主程序及 `ffmpeg`、`ffprobe`、`ffplay` 均为 x64。本次未运行 2.0.1 安装包。早期版本曾通过安装、编码和解码验证。 |
| Windows ARM64 | 2.0.1 NSIS 在 Windows 11 x64 上交叉构建通过 | 静态检查确认包内主程序及 `ffmpeg`、`ffprobe`、`ffplay` 均为 ARM64。尚未在 ARM64 真机上验证安装和启动。 |

[2026-12-25 验证的 Windows NSIS 本地构建](#windows-nsis-2026-12-25)同样标为 2.0.1，但随包媒体工具仅有项目自编译的 `ffmpeg` 和 `ffprobe` 8.1.4，不含 `ffplay`。已发布的 v2.0.1 安装包保持不变。两批验证结论分别适用于各自的构建。
