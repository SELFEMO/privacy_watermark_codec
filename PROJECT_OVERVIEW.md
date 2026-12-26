# 项目结构与实现总览

**`main` 版本 v2.0.2（待发布）** · [版本提交 `90b1a31`](https://github.com/SELFEMO/privacy_watermark_codec/commit/90b1a31db054966673ab39d1e95436ad8d13b2fb) · [已发布的 v2.0.1](https://github.com/SELFEMO/privacy_watermark_codec/releases/tag/release-v2.0.1)

## 应用结构

`src/` 是 Vue / TypeScript 界面，`src-tauri/` 负责原生命令、媒体调度、证据清单、FFmpeg、取消和进度；`crates/watermark-core/` 是不依赖 Tauri 的 Rust 核心。中英文、原有品牌与三种密钥模式均保留。实际验证范围见 [VALIDATION.md](VALIDATION.md)。

## 核心模块

| 文件 | 职责与设计原因 |
| --- | --- |
| `watermark.rs` | 协议编排、容量与严格 PSNR 门槛、空间投票、相位和原点、几何候选、完整性分类及历史读取。先完整校验头，再纠错和认证正文，相关分不能直接证明存在水印。 |
| `dwt_qim.rs` | Haar 方向差 QIM；任意像素原点直接求所需系数，避免逐块分配图片。 |
| `recovery.rs` | 请求级 10/60 秒预算、取消、盐值派生密钥和系数观测缓存；候选、镜像和阶段切换都不能重新计时。 |
| `sync.rs` | 精确方向置换、旋转/尺度/平移/水平剪切模型、浮点输出原点与白边直线估计；白边提供定位线索，不先裁掉偏移。 |
| `spectral.rs` | 多个分散窗口的块边缘能量谱，FFT 后精化频率，提供不依赖原图的角度和尺度证据。 |
| `pilot.rs` | 实验性独立周期同步信号与相位估计；块内常量偏移尽量避开方向系数。独立样本验收未通过，默认关闭。 |
| `bch.rs` | BCH 纠错/擦除；裁剪造成较多擦除时可用有界软列表，必须由载荷 CRC 与 AEAD 消除歧义。 |
| `payload.rs` | 公开头、紧凑加密载荷、视频时间轴身份和旧格式读取。 |
| `fingerprint.rs` | 全局与分区感知指纹。结果是内容相似性判断，平滑区域的近似亮度比较可能呈不确定。 |
| `keyfile.rs` / `crypto.rs` | 独立、共享、密码密钥，PBKDF2 和 ChaCha20-Poly1305；生产继续使用系统随机数，测试与固定夹具单独控制随机性。 |
| `scan.rs` / `dct.rs` | 无密钥公开头与元数据探测，以及历史 DCT 兼容。扫描不解密正文。 |

## 编码与格式兼容

编码计算指纹和容量自适应载荷，加密后进行 BCH 编码。默认新配置使用粗尺度 Haar 方向差和码字交织，让连续裁剪的损失分布到多个码字；头仍按绝对二维相位重复嵌入。输出 PNG，实际 RGB PSNR 必须严格高于 40 dB，不满足时不保存。

配置标识保存在公开头校验范围内：历史一级 Haar 为 0，历史金字塔为 1，新交织配置为 2，实验导频配置为 3。物理方向载体可复用，但正文路由按配置明确分支。继续读取历史 DCT、旧 Haar / 金字塔与原有密钥；旧应用不保证能读取新配置。实验配置只能由显式核心 API 请求，前端默认编码不启用它。

## 解码与恢复

1. 先读身份方向，以分散采样排列 64 种像素相位，只对高分项完整读取头；需要 CRC 通过。
2. 用原始宽高和公开头相位同余约束筛选正/负块原点，空间分区投票、纠错后认证正文。
3. 身份失败后先检查八种精确方向，再使用头中尺寸、带符号的白边直线、块周期频谱，必要时检查实验导频。
4. 统一校正内容尺度、画布、方向和浮点平移；半像素偏移在输出坐标中表示。候选去重且排除已尝试项后评分，完整头与正文认证决定成功。
5. 标准模式最多 10 秒，只验证证据支持的候选；深入模式最多 60 秒，继续粗到细的布局/旋转/缩放搜索。超时与取消直接传播，不能当成没有水印。
6. 为恢复结果建立原尺寸画布，比较全局/分区指纹，并报告旋转、镜像、水平剪切及平移。

同盐值只在请求内缓存一次派生密钥；当前校正图最多缓存四套观测，换候选时释放。扫描行、像素相位、几何评分、正文纠错和旧格式分支均检查停止状态。

## 视频与系统性能

FFmpeg 无跳帧抽取 RGB PNG，按源帧时间戳与时长保留可变帧率；编码为每帧写入加密片段身份与绝对序号，以无损 H.264 RGB 封装并保留可选音轨。封装后顺序回读全部成品帧，检查帧数、时间信息、正文和帧身份认证，并逐帧比较源图与成品的 RGB PSNR；最差帧的 PSNR 必须严格高于 40 dB，结果报告其帧号和数值。

解码保留逐帧检测，正常帧先并行快速读取；失败帧的几何恢复共享整段 10/60 秒预算。时间轴用 O(n log n) 对齐统计插入、删除、替换、重复和错序；旧视频缺少身份时保持不确定语义。

文件哈希采用流式读取。Linux AppImage 按块还原随包的媒体工具。目录递归导入使用后台线程，FFmpeg 进度优先读取自身报告，目录扫描回退限频。开发和构建会保留缓存。

## 前后端任务模型

macOS 原生窗口标题随当前页面和界面语言更新。各平台可从右上角「诊断」核对媒体工具的平台、实际路径、版本和 SHA-256。在「FFmpeg 许可与源码」中可以复制归档名和摘要。

在 macOS 上，点击红色关闭按钮或按 ⌘W 会隐藏窗口，保留输入并让任务继续运行。点击程序坞图标可恢复窗口。通过应用菜单或 ⌘Q 退出时，若任务仍在运行，可选择继续运行，或取消任务并等待收尾后退出。程序坞右键菜单的退出操作沿用系统行为。

`models.rs` 与 `src/types.ts` 保持 camelCase。请求可选择 standard / deep，结果有结构化错误码。任务运行时锁定执行参数。任务运行或导入期间，应用拒绝外部发起的编码、解码和扫描请求。进度事件合并，终态和取消不受节流影响。界面根据任务 ID 与路径或索引拒绝迟到事件。

公共任务区不随页签切换消失，是唯一的任务取消入口。取消标记在任务开始前写入也有效。提交取消请求后，界面显示正在取消，等待原命令结束后再确认取消状态。扫描取消时，后端返回 `ScanResponse.cancelled` 和已完成的 `items`，界面保留这些结果并标记任务已取消。

结果按稳定索引更新，每页 50 条，深入恢复仅替换原失败槽位。导入列表支持展开、分页和逐项删除。高级参数默认收起，视频参数按媒体显示。窄英文布局折为单列，小高度下保留窗口控制按钮。

## 自编译媒体工具与离线使用

[正式版 v2.0.1](https://github.com/SELFEMO/privacy_watermark_codec/releases/tag/release-v2.0.1) 使用第三方工具，来源与待核实项见[历史记录](src-tauri/vendor/ffmpeg/history/v2.0.1/README.md)。v2.0.2 在 Windows、macOS 和 Linux 的 x64、ARM64 六个目标上只随包提供自编译的 `ffmpeg` 与 `ffprobe` 8.1.4。仓库保留旧原件，安装包不带 `ffplay`。

| 环节 | 资源与职责 |
| --- | --- |
| [编译配方](scripts/ffmpeg/build.sh) | [源码锁](scripts/ffmpeg/sources.lock.json)固定八份输入。x264 用于无损 RGB H.264，dav1d 用于 AV1 解码，zlib 用于 PNG。媒体工具禁用网络协议。 |
| [登记与归档](scripts/ffmpeg/sources.mjs) | 按目标将工具和构建信息放在 `src-tauri/vendor/ffmpeg/self-built/<platform>/`，在 `distribution/` 记录原件摘要、编译参数及许可文件。六个目标共用一份对应源码归档。 |
| [开发清单](scripts/generate-ffmpeg-manifest.mjs) | `npm run desktop:dev` 按本机架构生成源码目录下的清单。开发时优先选用项目自编译工具，目标目录缺失时可使用项目内保留的原件。 |
| [正式打包](scripts/build-release.mjs) | 每个目标只读取已登记的自编译工具，核对架构、配置、原件摘要、许可和源码归档。Windows 与 Linux 使用 `target/.tauri/ffmpeg/<platform>/` 下的清单，macOS 使用临时签名副本。各平台均保留开发清单。 |
| [安装后运行](src-tauri/src/ffmpeg.rs) | 从包内资源目录选取工具并校验运行时摘要。AppImage 在本地还原 `.pwcbin`，复用校验通过的缓存。 |

用户无需另装 FFmpeg、修改 PATH 或联网下载视频组件。Windows 仍需 WebView2，Linux 桌面包依赖 GTK 3 和 WebKitGTK 4.1。准备构建依赖及补装系统组件可能需要联网。

## 主程序许可与源码分发

桌面应用和核心库采用 [Apache-2.0](LICENSE)。Windows 将正文放在安装根目录的 `LICENSE`，macOS 使用 `Contents/Resources/LICENSE`。Linux DEB 使用 `/usr/share/doc/privacy-watermark-codec/copyright`，RPM 和 AppImage 使用包内的 `/usr/share/licenses/privacy-watermark-codec/LICENSE`。

自编译媒体工具采用 GPL-3.0-or-later，第三方条款见[许可证与源码索引](src-tauri/vendor/ffmpeg/README.md)。[对应源码包](src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz)通过 Git LFS 保存，应用运行时无需解压它。发布时需将归档单独附到同一版本的 Release 草稿，在说明中写出准确文件名，再执行 `npm run ffmpeg:check-release -- release-v2.0.2`。该[检查](scripts/ffmpeg/check-release.mjs)核对本地材料、目标标签记录与草稿附件，不会发布版本。AppImage 额外携带的组件另按实际内容核对。

## macOS 打包与分发

在有访达桌面的 Mac 上，`npm run desktop:build` 默认构建当前架构的 APP 和 DMG。脚本为未签名的工具副本补签，再计算运行时摘要。Tauri 给应用做临时签名。制作 DMG 前先放入背景图、卷图标和 Applications 链接，让镜像容量覆盖全部资源。访达保存 660 × 400 的双语安装布局后，脚本在卷内启用图标。压缩成品只读挂载并通过签名、架构和工具摘要检查后，才复制到 `release/`。应用未获 Apple Developer ID 签名和公证。

<p><a href="https://github.com/SELFEMO/homebrew-tap"><img src="docs/assets/selfemo-brew-tap.svg" width="36" height="36" align="middle" alt=""> <strong>SELFEMO Homebrew Tap</strong></a> · <a href="https://github.com/SELFEMO/homebrew-tap/blob/main/Casks/privacy-watermark-codec.rb">图隐私水印编解码器 Cask 配置</a></p>

三个系统分别使用 `npm run desktop:build:windows:all`、`npm run desktop:build:macos:all` 和 `npm run desktop:build:linux:all`，默认生成两份 NSIS、两组 APP 和 DMG、两组 DEB 和 RPM。AppImage 是单独的可选构建。[Homebrew 工作流](.github/workflows/homebrew.yml)在正式发布后核对双架构 DMG 和 DEB 的四份附件摘要及标签版本，随后更新 Tap。详见[发布说明](README.zh-CN.md#双架构发布与-homebrew)。

## 能力边界与交付验证

支持的角度与尺度搜索范围不等于所有内容都能恢复；重采样、裁切和压缩可能永久消除信息。水平剪切只针对有直线补边证据的模型，不表示通用透视或非刚性变换恢复。指纹完整性与水印认证是不同结论，正文可成功提取而内容已修改。

当前 [v2.0.2 验证记录](VALIDATION.md#v202-验证记录)区分 Windows 和 Linux x64 真机验证、macOS 双架构安装包校验，以及六个目标的媒体工具检查。[历史记录](VALIDATION.md)保留此前的媒体样本、恢复边界和各版安装包摘要。
