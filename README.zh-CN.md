# 图隐私水印编解码器

**版本 2.0.1** | [English](README.md) | [简体中文](README.zh-CN.md) | [Wiki · 使用手册](https://github.com/SELFEMO/privacy_watermark_codec/wiki/Getting-Started-zh-CN)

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

### macOS 磁盘镜像

在 [GitHub Releases](https://github.com/SELFEMO/privacy_watermark_codec/releases) 下载与芯片对应的 DMG。Apple Silicon 选择 `arm64`，Intel 选择 `x64`。打开镜像，按中英文箭头提示将 **Privacy Watermark Codec** 拖到「应用程序」，复制完成后弹出镜像。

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

Linux 主机构建 AppImage 还需要：

```Shell
sudo apt install patchelf binutils file
```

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

视频功能需要 `ffmpeg` 和 `ffprobe`。项目默认从以下目录读取内置文件：

```text
src-tauri/vendor/ffmpeg/
```

最低目录结构：

```text
src-tauri/vendor/ffmpeg/windows_x64/ffmpeg.exe
src-tauri/vendor/ffmpeg/windows_x64/ffprobe.exe
src-tauri/vendor/ffmpeg/windows_arm64/ffmpeg.exe
src-tauri/vendor/ffmpeg/windows_arm64/ffprobe.exe

src-tauri/vendor/ffmpeg/macos_x64/ffmpeg
src-tauri/vendor/ffmpeg/macos_x64/ffprobe
src-tauri/vendor/ffmpeg/macos_amd64/ffmpeg
src-tauri/vendor/ffmpeg/macos_amd64/ffprobe
src-tauri/vendor/ffmpeg/macos_arm64/ffmpeg
src-tauri/vendor/ffmpeg/macos_arm64/ffprobe

src-tauri/vendor/ffmpeg/linux_x64/ffmpeg
src-tauri/vendor/ffmpeg/linux_x64/ffprobe
src-tauri/vendor/ffmpeg/linux_amd64/ffmpeg
src-tauri/vendor/ffmpeg/linux_amd64/ffprobe
src-tauri/vendor/ffmpeg/linux_arm64/ffmpeg
src-tauri/vendor/ffmpeg/linux_arm64/ffprobe
```

> `ffplay` 可选，缺少它不影响水印编码和解码。

添加或替换 FFmpeg 文件后，刷新清单：

```Shell
npm run ffmpeg:manifest
```

macOS 和 Linux 还要确保运行文件有执行权限：

```Shell
chmod +x src-tauri/vendor/ffmpeg/linux_x64/ffmpeg src-tauri/vendor/ffmpeg/linux_x64/ffprobe
chmod +x src-tauri/vendor/ffmpeg/linux_arm64/ffmpeg src-tauri/vendor/ffmpeg/linux_arm64/ffprobe
chmod +x src-tauri/vendor/ffmpeg/macos_x64/ffmpeg src-tauri/vendor/ffmpeg/macos_x64/ffprobe
chmod +x src-tauri/vendor/ffmpeg/macos_arm64/ffmpeg src-tauri/vendor/ffmpeg/macos_arm64/ffprobe
```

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

Linux 开发模式会在 Tauri 窗口启动前临时写入用户级 `.desktop` 文件和 hicolor 图标，让 GNOME/Ubuntu Dock 能把调试窗口匹配到真实应用图标。正常退出时，包装脚本会删除这些临时文件。

如果终端被强制关闭，或应用菜单/Dock 里残留开发态图标，请在项目根目录运行任意一个清理命令：

```Shell
npm run tauri:dev:cleanup
npm run linux:desktop:cleanup
```

两个清理命令调用同一个脚本。它们只删除项目托管的临时开发入口并刷新桌面/图标缓存，不会卸载 `.deb` 或 `.rpm` 安装包。

## 打包命令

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

发布构建会保留 `src-tauri/vendor/ffmpeg/manifest.json` 及其本地修改。`npm run desktop:dev` 和 `npm run ffmpeg:manifest` 仍会按当前主机架构刷新这份源码清单。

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
2. 以 `src-tauri/tauri.conf.json` 的版本为准，保持 npm、Rust 应用和 `watermark-core` 版本一致。准备两个 macOS Rust 目标及其 FFmpeg 资源，运行 `npm run desktop:build:macos:all`。脚本保留有效的上游签名，为未签名的构建副本补签，再生成 FFmpeg 运行时清单。Tauri 签署整个 APP，验签通过后生成 DMG，再只读挂载镜像核对签名和运行时哈希。
3. 在 Linux 使用 `npm run desktop:build:linux:all` 生成双架构 DEB 和 RPM。各平台构建会清理 `release/`，请分别保存产物。在 Finder 检查两份镜像的拖拽指引。Windows 工作流只上传 Actions 构建产物，仍需将所需安装包附到 Release。
4. 创建 `release-vX.Y.Z` 草稿，按原名上传 `privacy-watermark-codec-macos-{arm64,x64}.dmg` 和 `privacy-watermark-codec-linux-{arm64,x64}.deb` 共四份文件及其他要分发的安装包。确认上传完成且 GitHub 已提供 SHA-256 后再发布正式版。无需独立校验文件。摘要验证下载内容的一致性，不能证明发布者身份。预发布使用 `pre-release-vX.Y.Z` 并勾选 Prerelease。
5. [Homebrew 工作流](.github/workflows/homebrew.yml) 在正式版发布时核对标签源码版本和四份摘要，只推送 `Casks/privacy-watermark-codec.rb` 到 Tap 的 `main`。若先发布后补传，原配方保持不变。补齐后在 Actions → Update Homebrew Cask → Run workflow 选择 `main`，将 `release_tag` 填为已发布的正式标签（如 `release-v1.0.3`）。可为旧版首次补齐摘要，不能回退版本或替换已固定的同版摘要。修复安装包应发布新补丁版。

### Linux 稳定安装包

在 Linux 上，`npm run desktop:build` 和 `npm run desktop:build:linux` 默认生成**当前主机架构的 DEB 和 RPM**，不调用 AppImage 工具。在 Ubuntu 26.04 x64 主机上首次交叉编译 ARM64 前，依次执行 `rustup target add aarch64-unknown-linux-gnu` 和 `bash scripts/prepare-linux-arm64.sh`。脚本将交叉编译器和独立的 sysroot 放在 `temp/linux-arm64/` 下。详见 [ARM64 环境准备与安装包检查指南](LINUX_ARM64_BUILD.md)。

| 命令 | `release/` 中的产物 |
| --- | --- |
| `npm run desktop:build:linux:x64` | x64 的 DEB 和 RPM |
| `npm run desktop:build:linux:arm64` | ARM64 的 DEB 和 RPM |
| `npm run desktop:build:linux:all` | 先 x64 后 ARM64，共四个包 |

如果需要干净构建，请先另存旧安装包。双架构命令在开始时清理 `release/`，构建 ARM64 时保留本轮的 x64 产物。

```Shell
npm run clean &&
npm install --registry=https://registry.npmmirror.com &&
npm run desktop:build:linux:all
```

每个架构只调用一次 Tauri。任一必需格式失败时，命令返回非零状态，该架构的产物不会复制到 `release/`。如需单独生成某种格式或使用已有安装包入口，请按需选择以下命令。

```Shell
npm run tauri:build:linux:installers:x64
npm run tauri:build:linux:deb:x64
npm run tauri:build:linux:rpm:x64
```

ARM64 也提供对应别名：

```Shell
npm run tauri:build:linux:installers:arm64
npm run tauri:build:linux:deb:arm64
npm run tauri:build:linux:rpm:arm64
```

在架构匹配的 Ubuntu/Debian x64 目标机上，从项目根目录安装 DEB。

```Shell
sudo apt install ./release/privacy-watermark-codec-linux-x64.deb
```

需要卸载时，从原 DEB 文件读取包名并移除。

```Shell
sudo apt remove "$(dpkg-deb -f ./release/privacy-watermark-codec-linux-x64.deb Package)"
```

在 Fedora x64 目标机上通过 DNF 安装或卸载。ARM64 目标机请将上述及下列文件名中的 `x64` 换成 `arm64`。Ubuntu 26.04 构建的程序可能依赖较新的 glibc，目标发行版还需核对 WebKitGTK 等运行库，旧系统兼容性以实机结果为准。

```Shell
sudo dnf install ./release/privacy-watermark-codec-linux-x64.rpm
```

需要卸载时，从原 RPM 文件读取包名并移除。

```Shell
sudo dnf remove "$(rpm -qp --qf '%{NAME}' ./release/privacy-watermark-codec-linux-x64.rpm)"
```

### Linux AppImage，可选

AppImage 被保留为可选的 Linux 单文件分发格式。它适合“下载一个文件、赋权后直接运行”的场景，但维护成本高于 DEB/RPM，因为它依赖 linuxdeploy、AppImage helper 下载、WebKitGTK/GStreamer 依赖收集和本机 ELF 修补工具。

正常 AppImage 流程：

```Shell
npm run tauri:build:linux:appimage:diagnose
npm run tauri:build:linux:appimage:prefetch
npm run tauri:build:linux:appimage:x64
```

运行生成的 AppImage：

```Shell
chmod u+x ./release/privacy-watermark-codec-linux-x64.AppImage
./release/privacy-watermark-codec-linux-x64.AppImage
```

只有排查失败时才建议打开详细日志：

```Shell
PWC_APPIMAGE_VERBOSE=1 npm run tauri:build:linux:appimage:x64
```

如果 GitHub release-asset 下载慢或被拦截，构建脚本会先把所需 helper 二进制缓存到 `target/.tauri/pwc-appimage-tools`，把 raw linuxdeploy helper 脚本缓存到 `target/.tauri`，再为 Tauri 启动临时本地镜像。也可以提供镜像模板：

```text
PWC_APPIMAGE_TOOLS_MIRROR_TEMPLATE=https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset> npm run tauri:build:linux:appimage:prefetch
TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE=https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset> npm run tauri:build:linux:appimage:x64
```

AppImage 打包期间，Linux FFmpeg 二进制会临时编码为 `.pwcbin` 非 ELF 资源，避免 linuxdeploy 对大型预编译 FFmpeg 执行 `patchelf`。打包结束后源码目录会自动恢复。运行 AppImage 时，Rust 后端会把 `.pwcbin` 还原到用户可写缓存目录，并继续按清单哈希校验。AppImage 构建会设置 `LDAI_NO_APPSTREAM=1`，因为 appimagetool 可能把可选 AppStream 元数据警告当作致命错误；DEB/RPM 仍会安装系统 metainfo 文件。

### Linux 单架构全格式命令

```Shell
npm run tauri:build:linux:x64:all
```

该命令会先构建 DEB 和 RPM，再尝试 AppImage。如果 DEB/RPM 已经成功，而 AppImage 失败，脚本会保留 `release/` 中已经成功的安装包，并把 AppImage 标记为可选失败项。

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

主界面提供「编码水印」「解码检测」和「未知图片扫描」三个功能。点击页头语言切换旁的「诊断」可查看 FFmpeg 信息。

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

历史 Mac 验收见 [macOS 1.0.3 打包与启动记录](VALIDATION.md#macos-103)。[VALIDATION.md](VALIDATION.md) 单独保留了历史媒体样本与性能数据。各平台结论仅适用于所列版本和环境。

| 平台                       | 当前状态                    | 说明                                                                                                                                       |
| -------------------------- | --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Windows x64 | 2.0.1 NSIS 在 Windows 11 x64 上构建通过 | 开发版主窗口显示正常。静态检查确认包内主程序及 `ffmpeg`、`ffprobe`、`ffplay` 均为 x64。本次未运行 2.0.1 安装包。早期版本曾通过安装、编码和解码验证。 |
| Windows ARM64 | 2.0.1 NSIS 在 Windows 11 x64 上交叉构建通过 | 静态检查确认包内主程序及 `ffmpeg`、`ffprobe`、`ffplay` 均为 ARM64。尚未在 ARM64 真机上验证安装和启动。 |
| macOS ARM64 | 1.0.3 打包与原生启动通过 | 在 macOS 27.2.1 上生成 APP 和 DMG，直接从挂载的镜像在 Apple Silicon 上启动并检查主窗口。 |
| macOS x64 | 1.0.3 打包与 Rosetta 启动通过 | 已生成 Intel 版 APP 和 DMG，在 Apple Silicon 上从挂载的镜像转译启动。尚未在 Intel Mac 真机上验证。 |
| Linux x64 / amd64 DEB      | 已验证                      | 安装包可安装并启动；系统安装路径不可写时运行数据会回退到用户数据目录。                                                                     |
| Linux x64 / amd64 RPM      | 已通过本地转换/安装流程验证 | 安装后可启动；仍建议在原生 RPM 发行版上复核。                                                                                              |
| Linux x64 / amd64 AppImage | 可选格式                    | 当前失败已经进入 appimagetool 阶段，并卡在可选 AppStream 校验。AppImage 构建现在设置`LDAI_NO_APPSTREAM=1`；DEB/RPM 仍保留系统 metainfo。 |
| Linux ARM64 | DEB 和 RPM 交叉打包成功 | 在 Ubuntu 26.04 x64 上完成打包，尚未在 ARM64 真机上验证安装和运行。 |

## 安全提醒、

- `.key` 文件包含可用于解密的派生密钥材料，应按密码文件保管。
- 自定义密码模式的安全性取决于密码强度和保密性。
- 视频处理前会按清单校验 FFmpeg 文件；替换 FFmpeg 后必须重新生成清单再发布。

## 常见问题

### Windows 找不到 `link.exe`

当 Rust 报出 ``error: linker `link.exe` not found`` 时，多个依赖的构建脚本可能同时编译失败。项目预检会运行 `cargo --version`，该命令无法检查链接器是否可用。

请在 Visual Studio Installer 中检查[目标架构的 MSVC 生成工具和 Windows SDK](#windows-构建环境)。补装缺失的组件或修复已有组件后，重新打开命令提示符（CMD），重试原命令。

### AppImage 提示缺少工具

```Shell
npm run tauri:build:linux:appimage:diagnose
sudo apt install patchelf binutils file
```

### AppImage 在 AppStream 校验阶段失败

如果 `pwc-appimage-build.log` 中出现 `Failed to validate AppStream information with appstreamcli`，请使用当前更新后的代码重新构建。AppImage 构建现在会设置 `linuxdeploy-plugin-appimage` 支持的 `LDAI_NO_APPSTREAM=1`，因为 AppImage 元数据警告可能让 `appimagetool` 直接失败；DEB/RPM 安装包仍会包含系统 metainfo。

### AppImage 输出太长

正常构建不要使用 `PWC_APPIMAGE_VERBOSE=1`。只有 AppImage 失败且需要查看 `target/**/release/pwc-appimage-build.log` 时再打开详细输出。

### Linux Dock 仍显示旧图标

先取消固定旧图标，然后清理开发态入口并重新启动：

```Shell
npm run linux:desktop:cleanup
```

如果安装过系统包，可以刷新桌面缓存或注销后重新登录。

## 本地回归

```Shell
cargo test --workspace --offline -- --test-threads=2
npm run test:frontend
npm run test:workflow
npm run build
cargo build --workspace --offline
```

首次构建需先下载依赖。几何测试使用固定密文夹具，限制测试并发是为了避免多个带墙钟预算的恢复请求争用 CPU；应用中的图片批次逐张处理。生产编码继续使用系统安全随机数。所有输出实测 PSNR 必须严格高于 40 dB；质量门槛不等于对所有攻击的恢复保证。
