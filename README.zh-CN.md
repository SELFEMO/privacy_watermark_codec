# 图隐私水印编解码器

**版本 2.0.2**（`main`，待发布） | [正式版 v2.0.2](https://github.com/SELFEMO/privacy_watermark_codec/releases/tag/release-v2.0.2) | [English](README.md) | [简体中文](README.zh-CN.md) | [Wiki · 使用手册](https://github.com/SELFEMO/privacy_watermark_codec/wiki/Getting-Started-zh-CN)

图隐私水印编解码器是一款本地优先的桌面应用，用于把加密后的隐形隐私水印嵌入图片或视频，也可以使用匹配的 `.key` 文件或自定义密码提取水印文本，并通过感知指纹报告疑似篡改状态。

> 项目基于 Tauri、Vue 和 Rust。媒体文件、密码、密钥文件都在本机处理，不上传网络。

## AI 编程提示

本项目由 AI 辅助编程完成。正式发布或生产使用前，应由开发者复核代码、在目标平台重新测试、使用自有样本验证水印效果，并确认所有第三方二进制文件的许可证合规性。

## 功能概览

- 支持单张图片、批量图片、视频水印编码。
- 支持图片和视频水印解码。
- 支持独立密钥、批次共享密钥、自定义密码三种密钥模式。
- 使用 PBKDF2-HMAC-SHA256 派生密钥，使用 ChaCha20-Poly1305 加密载荷。
- 新编码媒体采用三级 Haar 金字塔 DWT-QIM 和 BCH 码字交织，在粗尺度方向系数中承载水印；兼容历史 DWT-QIM 配置与 DCT 文件、现有密钥。交织降低裁剪集中抹去单个码字的风险，恢复仍须通过完整头校验与正文加密认证。
- 视频解码使用 O(n log n) 时间轴序列对齐，分别统计插入、删除、替换、重复与错序帧，并输出实际/原始帧区间。
- 图片默认使用最多 10 秒的标准恢复，失败项可单独选择最多 60 秒的深入恢复。通过白边直线、分散窗口块周期、像素相位和原点约束恢复旋转、缩放与裁边；超时、无有效头、正文损坏和凭据错误分别报告。具体通过与失败样本见 [验证报告](VALIDATION.md)，不保证任意重采样后都可恢复。
- 使用感知指纹报告全局篡改状态和疑似篡改区域。
- 支持未知图片扫描项目水印头，以及常见隐私/AI 元数据痕迹。
- 支持中英文界面、跨页签公共任务进度、确认后台退出后的取消状态、文件逐项删除和每页 50 条结果。
- 独立周期同步导频已有实验实现，但独立样本未通过恢复门槛，默认关闭；不降低 PSNR 或认证要求启用。新格式输出需要本次更新后的阅读器，历史图片继续兼容。
- 所有“选择…”区域同时支持点击和原生拖放；媒体区域可拖入文件夹并递归追加受支持文件，输出目录与密钥区域会按类型校验。
- Windows 安装后提供分组图片右键菜单。

## 安装

[官网下载中心](https://selfemo.github.io/privacy_watermark_codec/?lang=zh-CN#download)和 Homebrew 当前提供 [v2.0.1 正式版](https://github.com/SELFEMO/privacy_watermark_codec/releases/tag/release-v2.0.1)。如需提前试用 **v2.0.2**，可[从源码构建](#打包命令)。两者使用的媒体工具见[版本对照](https://github.com/SELFEMO/privacy_watermark_codec/wiki/FFmpeg-zh-CN)。

视频处理使用内置的 `ffmpeg` 和 `ffprobe`，可离线运行。无需另装 FFmpeg 或编解码插件、配置 `PATH`，首次启动也无需下载媒体工具。Windows 仍需要 WebView2，若系统缺少该组件，安装程序可能联网下载。Linux 桌面安装包仍依赖 GTK 3、WebKitGTK 4.1 等系统库。

Linux 安装版会在进程内补充 GTK 所需的系统命令路径。如果启动器清空了 `PATH`，AppImage 可用 `--appimage-extract-and-run` 启动。需要挂载时，请用 `FUSERMOUNT_PROG` 指定 FUSE 辅助程序的绝对路径，详见 [Linux 启动说明](LINUX_BUILD.zh-CN.md#安装与卸载)。

应用和 `watermark-core` 采用 [Apache-2.0](LICENSE)。v2.0.2 的[打包脚本](scripts/build-release.mjs)把项目 `LICENSE` 放入 Windows 安装根目录和 macOS 应用的 `Contents/Resources/`。Linux DEB 使用 `/usr/share/doc/privacy-watermark-codec/copyright`，RPM 和 AppImage 使用包内的 `/usr/share/licenses/privacy-watermark-codec/LICENSE`。媒体工具的[许可声明](src-tauri/vendor/ffmpeg/LICENSE.txt)单独存放在 `vendor/ffmpeg/`。

### macOS 磁盘镜像

先查看「关于本机」，再到 [GitHub Releases](https://github.com/SELFEMO/privacy_watermark_codec/releases) 下载对应的 DMG。Apple 芯片请选择原生 `arm64` 版，Intel Mac 请选择 `x64` 版。若在 Apple 芯片 Mac 上使用 Intel 版，请在升级到 macOS 28 前换用 `arm64` 版。根据 [Apple 的说明](https://support.apple.com/zh-cn/102527)，从该版本起，Rosetta 将仅支持部分旧款游戏。

打开镜像，按中英文箭头提示将 **Privacy Watermark Codec** 拖到「应用程序」，复制完成后弹出镜像。

### 通过 Homebrew 管理 macOS 和 Linux 安装

<p><a href="https://github.com/SELFEMO/homebrew-tap"><img src="docs/assets/selfemo-brew-tap.svg" width="36" height="36" align="middle" alt=""> <strong>SELFEMO Homebrew Tap</strong></a> · <a href="https://github.com/SELFEMO/homebrew-tap/blob/main/Casks/privacy-watermark-codec.rb">图隐私水印编解码器 Cask 配置</a></p>

同一 Cask 支持 ARM64 和 x64。macOS 使用 DMG，Linux 从 DEB 提取应用，需要系统提供 GTK 3 和 WebKitGTK 4.1。新版配方按平台和架构校验 GitHub Release 提供的 SHA-256，已上线的版本和校验值以上方 Cask 为准。

安装

```shell
brew install --cask selfemo/tap/privacy-watermark-codec
```

升级

```shell
brew upgrade --cask selfemo/tap/privacy-watermark-codec
```

卸载

```shell
brew uninstall --cask selfemo/tap/privacy-watermark-codec
```

若 Homebrew 提示信任，请先核对来源，再运行 `brew trust --cask selfemo/tap/privacy-watermark-codec`。通过 Homebrew 安装后，继续用它升级，避免混装原生安装包。

### macOS 首次打开

新构建使用 Ad-hoc 签名，未使用 Apple Developer ID，也未获 Apple 公证。旧版镜像的签名状态可能不同。若提示无法验证开发者，请先核实来源和完整性，再按 [Apple 官方指引](https://support.apple.com/zh-cn/102445) 在「系统设置 → 隐私与安全性」中为该应用选择「仍要打开」。

若提示「应用已损坏」，请停止启动，核对芯片架构、下载文件的 SHA-256 与对应发布资产摘要，并检查应用资源和内嵌程序的签名。可运行 `codesign --verify --deep --strict --verbose=2 "/Applications/Privacy Watermark Codec.app"`。验签失败时请勿绕过系统保护。

## 项目结构

```text
privacy-watermark-codec/
├─ src/                         Vue 前端
├─ src/components/              UI 组件和品牌标识
├─ src-tauri/                   Tauri 壳、命令、打包配置、视频调度
├─ src-tauri/icons/             应用图标
├─ src-tauri/linux/             Linux 桌面入口、安装脚本和 AppImage 辅助文件
├─ src-tauri/macos/             DMG 中英文安装引导背景
├─ src-tauri/vendor/ffmpeg/     内置 FFmpeg 文件和生成的清单
├─ src-tauri/windows/           NSIS 安装钩子
├─ crates/watermark-core/       Rust 水印、加密、密钥、扫描与篡改检测核心
├─ scripts/                     开发、发布、FFmpeg、AppImage 辅助脚本
├─ docs/                        无依赖的中英文 GitHub Pages 站点
└─ .github/workflows/           发布工作流
```

## GitHub Pages

静态产品网页位于 `docs/`。在 GitHub Pages 中选择 **Deploy from a branch**、默认分支和 `/docs` 目录即可直接发布。网页无外部构建依赖，支持中英文与明暗主题，并会读取 GitHub 的公开 Release 资产；接口不可用时仍保留静态发布页入口。

## 环境准备

从源码构建需要 Node.js（含 npm）、Rust 和当前平台的 [Tauri 原生依赖](https://v2.tauri.app/start/prerequisites/)。

Linux 依赖和首次构建步骤见 [Linux 构建指南](LINUX_BUILD.zh-CN.md#准备主机环境)。

### Windows 构建环境

使用已发布的 Windows 安装包无需安装 Rust 或 MSVC。在 Windows x64 上从源码构建时，请先准备以下工具。

1. 在 [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) 安装器中选择 **使用 C++ 的桌面开发**，确认已勾选 **MSVC x64/x86 生成工具** 和 **Windows SDK**（本项目使用 Windows 11 SDK 验证）。无需安装完整的 Visual Studio IDE。
2. 通过 [rustup](https://rustup.rs/) 安装 Rust 时选择 MSVC 工具链（`x86_64-pc-windows-msvc`）。运行开发版还需要 [WebView2 运行时](https://v2.tauri.app/start/prerequisites/#webview2)。
3. 使用 Git LFS [恢复各目标架构的 FFmpeg 二进制文件](#克隆项目并恢复-ffmpeg-大文件)。

在 x64 主机上[交叉构建 ARM64](https://v2.tauri.app/distribute/windows-installer/#building-for-32-bit-or-arm) 时，还需在 Visual Studio Installer 中勾选 **MSVC ARM64/ARM64EC 生成工具**。首次构建 ARM64 安装包或运行双架构命令 `npm run desktop:build:windows:all` 前，请为当前 Rust 工具链添加 ARM64 编译目标。

```bat
rustup target add aarch64-pc-windows-msvc
```

## 克隆项目并恢复 FFmpeg 大文件

推荐使用 Git 克隆：

```Shell
git clone https://github.com/SELFEMO/privacy_watermark_codec.git
cd privacy_watermark_codec
```

如果 FFmpeg 二进制通过 Git LFS 管理，克隆后执行：

```Shell
git lfs install
git lfs pull
```

如果 Ubuntu 或 Debian 提示没有 `git lfs` 命令：

```Shell
sudo apt update
sudo apt install -y git-lfs
git lfs install
git lfs pull
```

GitHub 页面里的源码 ZIP 不一定包含 Git LFS 二进制对象。需要直接构建时，建议使用完整 Git 克隆或发布包源码。

## FFmpeg 文件

**v2.0.2** 在 Windows、macOS 和 Linux 的 x64、ARM64 安装包中仅内置项目自编译的 `ffmpeg` 与 `ffprobe` 8.1.4，许可为 GPL-3.0-or-later。仓库保留旧版原件，`ffplay` 不再随包分发。[已发布的 v2.0.1](https://github.com/SELFEMO/privacy_watermark_codec/releases/tag/release-v2.0.1) 使用第三方构建，详见[旧版来源记录](src-tauri/vendor/ffmpeg/history/v2.0.1/README.md)。

如需**当前构建的对应源码**，请下载 [Git LFS 归档](src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz)，并与 [bundle.json](src-tauri/vendor/ffmpeg/source/bundle.json) 中的 SHA-256 比对。v2.0.2 发布后，请在该版本 Release 的 **Assets** 下查找同名附件。应用的「诊断 → FFmpeg 许可与源码」提供归档名和摘要。使用应用无需下载源码包。详见[许可索引](src-tauri/vendor/ffmpeg/README.md)和[重建说明](scripts/ffmpeg/README.md)。

正式打包使用 `src-tauri/vendor/ffmpeg/` 下的以下文件。

| 路径 | 内容 |
| --- | --- |
| `self-built/<platform>/` | `ffmpeg`、`ffprobe`（Windows 下均带 `.exe` 后缀）和 `build-info.txt` |
| `distribution/<platform>.json` | 构建参数和原件哈希值 |
| `source/ffmpeg-corresponding-source-8.1.4.tar.xz` | 正式打包必需的完整对应源码包 |

`<platform>` 可取 `windows_x64`、`windows_arm64`、`macos_x64`、`macos_arm64`、`linux_x64` 或 `linux_arm64`。开发版直接读取上述源码目录，缺少对应自编译目录时可使用 `<platform>/` 下的原件。运行 `npm run ffmpeg:manifest` 可刷新开发清单。

## 构建缓存清理

手动清理全部可再生构建产物和缓存：

```Shell
npm run clean
```

也可以只清理指定范围：

```Shell
npm run clean:frontend
npm run clean:rust
npm run clean:release
```

默认清理范围包括前端 `dist`/Vite 缓存、Cargo `target` 目录、Tauri 临时目录以及 `release` 安装包目录。清理过程不会删除 `node_modules`，也不会删除 `src-tauri/vendor/ffmpeg` 中的内置媒体工具。

现有 `desktop:dev`、`desktop:build` 命令、前端构建和 Tauri 构建保留 Cargo 与前端增量缓存，不会自动全量清理。发布脚本只整理待交付目录；需要重新开始构建时显式执行上述清理命令。`cargo build` 和 `cargo test` 无须先清理。

需要完整清理后重新构建时，在 Windows CMD、Windows PowerShell 或 PowerShell 中统一执行：

```Shell
npm run desktop:build:clean
```

需要完整清理后启动开发模式时，使用 `npm run desktop:dev:clean`。两个命令都依次执行 `npm run clean`、`npm install --registry=https://registry.npmmirror.com`，然后执行现有桌面构建或开发入口，清理范围与上述说明一致。任一步骤失败就立即停止，并保留该步骤的退出码，避免前序失败后继续安装或构建。工作流直接向 npm CLI 传递参数，不依赖终端分隔符；在 CMD 中，包含分号的命令字符串可能让 npm 收到 `clean;` 这样的字面脚本名。

如果 PowerShell 的执行策略阻止 `npm.ps1`，改用 `npm.cmd run desktop:build:clean` 或 `npm.cmd run desktop:dev:clean`，无需修改系统执行策略。

可以先预览步骤，预览不会执行清理、安装或桌面命令；也可以将构建选项传递给现有构建入口：

```Shell
npm run desktop:build:clean -- --dry-run
npm run desktop:build:clean -- --arch x64
```

`desktop:dev:clean` 同样支持 `--dry-run`。npm 的 `--` 之后的构建参数会透传给现有构建入口，工作流会消费自身的 `--dry-run` 选项。如果向工作流传入额外的 `--` 分隔符，其后的参数会原样透传。

## 开发运行

安装前端依赖：

```Shell
npm install
```

启动桌面开发模式：

```Shell
npm run desktop:dev
```

`npm run desktop:dev` 是推荐的桌面开发入口；为兼容已有脚本，`npm run tauri:dev` 仍提供完全相同的行为。两个命令都会保留编译缓存，完成环境预检、FFmpeg 清单生成并启动 Tauri。

桌面启动器默认优先使用 `127.0.0.1:1420`。如果该端口已被其他程序占用，或落入 Windows/Hyper-V 的系统保留端口范围，启动器会先探测可绑定端口，再通过 Tauri 的运行时配置把同一个地址同步给 Vite 与 WebView。终端会输出实际使用的开发地址，因此无需手动修改 `vite.config.ts` 或 `tauri.conf.json`。单独执行 `npm run dev` 时，Vite 也允许自动选择其他可用端口。

## 打包命令

运行 `npm run ffmpeg:manifest:strict` 可核对本地二进制、分发记录、源码锁定文件、构建脚本和完整对应源码包。正式打包命令会逐个目标执行此项检查。开发模式无需源码包。

打包时按目标架构单独生成 FFmpeg 清单，保留 `src-tauri/vendor/ffmpeg/manifest.json` 及其本地修改。开发命令 `npm run desktop:dev` 和 `npm run ffmpeg:manifest` 会按当前主机架构刷新这份源码清单。

构建当前平台默认包：

```Shell
npm run desktop:build
```

`npm run desktop:build` 与 `npm run tauri:build` 等价。也可以使用 `desktop:build:windows`、`desktop:build:macos` 或 `desktop:build:linux` 作为对应平台的简化入口。

### Windows

每次构建请选择一条命令。脚本默认清空 `release/`，请先另存需要保留的安装包。

| 目标架构 | 安装包 | 命令 |
| --- | --- | --- |
| x64 + ARM64 | 2 × NSIS `.exe` | `npm run desktop:build:windows:all` |
| 当前主机架构 | NSIS `.exe` | `npm run tauri:build:windows` |
| x64 | NSIS `.exe` | `npm run tauri:build:windows:nsis:x64` |
| ARM64 | NSIS `.exe` | `npm run tauri:build:windows:nsis:arm64` |
| x64 | MSI `.msi` | `npm run tauri:build:windows:msi:x64` |
| ARM64 | MSI `.msi` | `npm run tauri:build:windows:msi:arm64` |
| 当前主机架构 | NSIS `.exe` + MSI `.msi` | `npm run tauri:build:windows:all` |
| x64 | NSIS `.exe` + MSI `.msi` | `npm run tauri:build:windows:all:x64` |
| ARM64 | NSIS `.exe` + MSI `.msi` | `npm run tauri:build:windows:all:arm64` |

`desktop:build:windows:all` 先构建 x64，再为 ARM64 构建传入 `--keep-release`，使两个 NSIS 安装包都保留在 `release/` 中。

Windows 发布构建按目标架构分别生成 FFmpeg 清单，路径为 `target/.tauri/ffmpeg/windows_x64/manifest.json` 或 `target/.tauri/ffmpeg/windows_arm64/manifest.json`。每个安装包都将对应清单放在 `vendor/ffmpeg/manifest.json`，其中的构建信息和 SHA-256 摘要与目标架构匹配。

`tauri:build:windows:all` 系列命令为单个架构生成 NSIS 和 MSI 两种安装包。构建 MSI 时，还需确认 Windows 已启用 [VBScript 可选功能](https://v2.tauri.app/start/prerequisites/#vbscript-for-msi-installers)。

### macOS

在有 Finder 桌面的 Mac 上，`desktop:build`、`desktop:build:clean`、`desktop:build:macos` 和 `tauri:build` 默认生成当前架构的 `.app` 和 `.dmg`。每个架构只调用一次 Tauri，两种包都生成后才复制到 `release/`。

下列前三个命令只生成 `.app`，带 `:dmg` 后缀的命令同时生成两种包。

```Shell
npm run tauri:build:macos
npm run tauri:build:macos:x64
npm run tauri:build:macos:arm64
npm run tauri:build:macos:dmg
npm run tauri:build:macos:x64:dmg
npm run tauri:build:macos:arm64:dmg
```

#### 双架构发布与 Homebrew

1. 在应用仓库的 Actions Secrets 中设置 `HOMEBREW_TAP_TOKEN`，使用仅对 [SELFEMO/homebrew-tap](https://github.com/SELFEMO/homebrew-tap) 有 Contents 读写权限、可直接提交到默认分支的细粒度令牌。
2. 以 `src-tauri/tauri.conf.json` 的版本为准，保持 npm、Rust 应用和 `watermark-core` 版本一致。准备两个 macOS Rust 目标及其 FFmpeg 资源，运行 `npm run desktop:build:macos:all`。脚本保留已有的有效签名，为未签名的构建副本补签，再生成 FFmpeg 运行时清单。Tauri 签署整个 APP，验签通过后生成 DMG，再只读挂载镜像核对签名和运行时哈希。
3. 在 Windows 上运行 `npm run desktop:build:windows:all` 生成两份 NSIS，在 Linux 上运行 `npm run desktop:build:linux:all` 生成双架构 DEB 和 RPM。各平台构建默认清空 `release/`，请分别保存产物。在访达中核对两份镜像的拖拽指引。[Windows 标签工作流](.github/workflows/release.yml)只上传 x64 Actions 构件。
4. 发布 v2.0.2 时，为 `release-v2.0.2` 标签创建草稿。按原名上传各平台安装包。Homebrew 需要两份 `privacy-watermark-codec-macos-{arm64,x64}.dmg` 和两份 `privacy-watermark-codec-linux-{arm64,x64}.deb`。另附 [`ffmpeg-corresponding-source-8.1.4.tar.xz`](src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz)，在发布说明中写明这个完整文件名。
5. 等待 GitHub 生成附件摘要。登录 GitHub CLI，在与标签对应的工作副本中执行 `npm run ffmpeg:check-release -- release-v2.0.2`。[检查脚本](scripts/ffmpeg/check-release.mjs)比对本地源码归档、标签中的元数据与草稿附件。安装包需另行核对后再发布。预发布版使用 `pre-release-vX.Y.Z` 并勾选 Prerelease。
6. [Homebrew 工作流](.github/workflows/homebrew.yml) 在正式版发布时核对标签源码版本和四份摘要，只推送 `Casks/privacy-watermark-codec.rb` 到 Tap 的 `main`。若先发布后补传，原配方保持不变。补齐后在 Actions → Update Homebrew Cask → Run workflow 选择 `main`，将 `release_tag` 填为已发布的正式标签（如 `release-v2.0.2`）。可为旧版首次补齐摘要，不能回退版本或替换已固定的同版摘要。修复安装包应发布新补丁版。

### Linux

| 构建目标 | 命令 |
| --- | --- |
| 本机架构的 DEB 和 RPM | `npm run desktop:build:linux` |
| x64 和 ARM64 的 DEB 和 RPM，共四个包 | `npm run desktop:build:linux:all` |
| 本机架构的 AppImage | `npm run tauri:build:linux:appimage` |

打包默认清空 `release/`。首次交叉编译 ARM64、追加 AppImage 或检查安装包时，请参阅 [Linux 构建指南](LINUX_BUILD.zh-CN.md)。

## 发布产物

发布脚本会把可分发产物复制到：

```text
release/
```

规范文件名示例：

```text
privacy-watermark-codec-windows-x64.exe
privacy-watermark-codec-windows-arm64.exe
privacy-watermark-codec-windows-x64.msi
privacy-watermark-codec-macos-x64.app
privacy-watermark-codec-macos-x64.dmg
privacy-watermark-codec-linux-x64.deb
privacy-watermark-codec-linux-x64.rpm
privacy-watermark-codec-linux-arm64.deb
privacy-watermark-codec-linux-arm64.rpm
privacy-watermark-codec-linux-x64.AppImage
```

Tauri 原始输出仍保留在 `target/**/release/bundle/`。

## 运行数据存储策略

便携运行和开发模式会优先使用可执行文件旁边的可写目录：

```text
PrivacyWatermarkCodecData/
├─ webview-data/
└─ work/
```

Linux DEB/RPM 通常安装到普通用户不可写的系统路径。此时软件会自动回退到用户数据目录，例如：

```text
~/.local/share/privacy-watermark-codec/PrivacyWatermarkCodecData/
├─ webview-data/
└─ work/
```

该回退用于避免 Linux 安装包在创建 WebView 窗口前直接退出。

## 软件使用

主界面提供「编码水印」「解码检测」和「未知图片扫描」三个功能。点击页头语言切换旁的「诊断」可查看 FFmpeg 提供方、许可证、源码获取情况和文件哈希。若打包时补签，运行时清单记录签名后的文件哈希，可能与原件不同。

在 macOS 上，点击红色关闭按钮或按 ⌘W 会隐藏窗口，保留当前输入，正在运行的任务也会继续。点击程序坞中的应用图标可恢复窗口。

如需退出，请使用应用菜单中的「退出」或按 ⌘Q。若有任务正在运行，可选择继续任务，或取消任务并等待收尾完成后退出。从程序坞右键菜单退出时不会显示此确认提示。

三个功能页的媒体选择区都支持点击选择和拖放。新文件会按路径去重后追加到列表中。如需替换整批文件，请先清空列表。

### 编码

1. 进入编码模式。
2. 点击选择图片/视频，或把文件、多个文件、文件夹直接拖到媒体选择区域；文件夹会递归筛选受支持媒体。
3. 点击选择输出目录，或把目标文件夹拖到输出目录区域。
4. 输入水印文本。
5. 选择独立密钥、批次共享密钥或自定义密码。独立密钥和批次共享密钥模式都会写入 `.key` 文件。使用自定义密码时可自行选择是否写入。
6. 开始编码。
7. 只要有媒体编码成功，就可以点击「打开输出目录」。独立密钥模式打开所选目录，批次共享密钥和自定义密码模式打开本批次的子目录。请保存输出媒体、生成的 `.key` 文件和证据清单。

### 解码

1. 进入解码模式。
2. 点击选择已编码媒体，或把文件/文件夹拖到媒体区域继续追加。
3. 点击选择或拖入 `.key`/JSON 密钥文件，也可以输入原始自定义密码。已导入的密钥文件可逐个移除。
4. 开始解码与检测。
5. 查看提取文本、篡改状态和疑似篡改区域。恢复失败项可单独选择深入恢复；技术详情单独展开。

### 扫描

1. 点击选择未知图片、拖入图片/文件夹，或从 Windows 右键菜单导入。
2. 开始扫描。如需中止，点击公共任务栏中的「取消任务」，已完成的扫描结果会保留。
3. 查看是否发现项目水印头、隐私元数据或 AI 水印痕迹。

关键词线索未经验证。检测到项目水印头只表示图片可能包含本项目加密水印。没有密钥或密码时不会显示水印正文。未检出水印也不代表图片一定没有水印。

## 当前验证状态

### v2.0.2 待发布版本

[`90b1a31`](https://github.com/SELFEMO/privacy_watermark_codec/commit/90b1a31db054966673ab39d1e95436ad8d13b2fb) 对应的验收范围见 [v2.0.2 验证记录](VALIDATION.md#v202-验证记录)。三个系统的 x64 和 ARM64 共六个目标均通过了 FFmpeg 资源检查。

| 平台 | 已完成的验证 |
| --- | --- |
| Windows x64、Linux x64 | 维护者确认已分别在真机上验证 v2.0.2。 |
| macOS ARM64 | APP 与 DMG 通过版本、签名、许可和安装布局检查。清空子进程 PATH 后，镜像内的两项工具可写入并读取 H.264 视频。 |
| macOS Intel x64 | APP 与 DMG 通过版本、架构、签名、许可和安装布局检查，尚未在 Intel Mac 上运行。 |
| Windows ARM64、Linux ARM64 | 媒体工具和分发材料已核验，尚无本版 ARM64 真机记录。 |

### 早期构建与正式版记录

以下结果按原有版本和样本保留。

2026-12-25 验证的 [Windows NSIS](VALIDATION.md#windows-nsis-2026-12-25) 和 [Linux DEB、RPM、AppImage](VALIDATION.md#linux-2026-12-25) 是版本号仍为 2.0.1 的本地构建。当时已内置项目自编译的 `ffmpeg` 和 `ffprobe` 8.1.4，未打包 `ffplay`。Windows 构建还包含 `.key` 权限修复和 npm 依赖更新。已发布的 v2.0.1 安装包保持不变。

历史 Mac 验收见 [macOS 1.0.3 打包与启动记录](VALIDATION.md#macos-103)。[VALIDATION.md](VALIDATION.md) 单独保留了历史媒体样本与性能数据。各平台结论仅适用于所列版本和环境。

| 平台                       | 历史状态                    | 说明                                                                                                                                       |
| -------------------------- | --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Windows x64 | NSIS 在 Windows 11 x64 真机上安装并验证通过 | 清空应用进程的 `PATH` 并限制 WebView2 联网后，安装版完成了 12 帧视频的离线编码和解码，并准确识别出副本中删去的原始第 6 帧。新生成的 `.key` 仅向当前用户授予读取和删除权限，直接删除成功。 |
| Windows ARM64 | 在 Windows 11 x64 上交叉构建，仅通过静态验证 | 包内主程序、`ffmpeg.exe` 和 `ffprobe.exe` 均为 ARM64，两个工具的哈希与 ARM64 清单一致。尚未在 ARM64 真机上验证安装、启动、媒体处理或 `.key` 权限。 |
| macOS ARM64 | 1.0.3 打包与原生启动通过 | 在 macOS 27.2.1 上生成 APP 和 DMG，直接从挂载的镜像在 Apple Silicon 上启动并检查主窗口。 |
| macOS x64 | 1.0.3 打包与 Rosetta 启动通过 | 已生成 Intel 版 APP 和 DMG，在 Apple Silicon 上从挂载的镜像转译启动。尚未在 Intel Mac 真机上验证。 |
| Linux x64 Homebrew Cask | [2.0.1 实机安装通过](VALIDATION.md#linux-x64-homebrew-cask-201) | Ubuntu 26.04.1、Homebrew 7.0.22。通过桌面入口启动，GTK 加载图标，发行包内三项 FFmpeg 工具的路径、版本和 SHA-256 均已核对。 |
| Linux x64 / amd64 DEB | [Ubuntu 26.04.1 实机安装通过](VALIDATION.md#linux-2026-12-25) | 从空 `PATH` 启动后，文件选择器、离线视频编码、解码与删帧检测均通过。 |
| Linux x64 / amd64 RPM | [Ubuntu 转换安装通过](VALIDATION.md#linux-2026-12-25) | 转换后的主程序和全部媒体资源与原 RPM 一致，离线视频验证通过。尚未在原生 RPM 发行版上安装。 |
| Linux x64 / amd64 AppImage | [只读挂载与解包运行通过](VALIDATION.md#linux-2026-12-25) | 空 `PATH` 下，挂载模式显式指定 FUSE 辅助程序，解包模式无需 FUSE。两种模式均通过离线视频验证。 |
| Linux ARM64 | [DEB 和 RPM 交叉构建及静态检查通过](VALIDATION.md#linux-2026-12-25) | 主程序及两项媒体工具均为 AArch64，工具哈希与 ARM64 清单一致。尚未在 ARM64 真机上验证安装和运行。 |

### Windows 2.0.1 历史验证

| 平台 | 早期构建 | 含 `ffplay` 的安装包验证记录 |
| --- | --- | --- |
| Windows x64 | 2.0.1 NSIS 在 Windows 11 x64 上构建通过 | 开发版主窗口显示正常。静态检查确认包内主程序及 `ffmpeg`、`ffprobe`、`ffplay` 均为 x64。本次未运行 2.0.1 安装包。早期版本曾通过安装、编码和解码验证。 |
| Windows ARM64 | 2.0.1 NSIS 在 Windows 11 x64 上交叉构建通过 | 静态检查确认包内主程序及 `ffmpeg`、`ffprobe`、`ffplay` 均为 ARM64。尚未在 ARM64 真机上验证安装和启动。 |

## 安全提醒

- `.key` 文件包含可用于解密的派生密钥材料，应按密码文件保管。
- 自定义密码模式的安全性取决于密码强度和保密性。
- 视频处理前会按运行清单校验工具。更换工具后，请在打包前[登记新构建并生成匹配的对应源码归档](scripts/ffmpeg/README.md)。

## 常见问题

### Windows 找不到 `link.exe`

当 Rust 报出 ``error: linker `link.exe` not found`` 时，多个依赖的构建脚本可能同时编译失败。项目预检会运行 `cargo --version`，该命令无法检查链接器是否可用。

请在 Visual Studio Installer 中检查[目标架构的 MSVC 生成工具和 Windows SDK](#windows-构建环境)。补装缺失的组件或修复已有组件后，重新打开命令提示符（CMD），重试原命令。

### Linux 构建与桌面问题

有关交叉编译依赖、AppImage 下载与挂载、GStreamer 插件和 Dock 图标，请查看 [Linux 常见问题](LINUX_BUILD.zh-CN.md#常见问题)。

## 本地回归

```Shell
cargo test --workspace --offline -- --test-threads=2
npm run test:frontend
npm run test:workflow
npm run build
cargo build --workspace --offline
```

首次构建需先下载依赖。几何测试使用固定密文夹具，限制测试并发是为了避免多个带墙钟预算的恢复请求争用 CPU；应用中的图片批次逐张处理。生产编码继续使用系统安全随机数。所有输出实测 PSNR 必须严格高于 40 dB；质量门槛不等于对所有攻击的恢复保证。
