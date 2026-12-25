# 图隐私水印编解码器 Linux 构建指南

[English](LINUX_BUILD.md) · [简体中文](LINUX_BUILD.zh-CN.md) · [返回项目说明](README.zh-CN.md)

以下命令在项目根目录用 Bash 执行，涵盖 Linux 本机打包和 Ubuntu 26.04 x64 上的 ARM64 交叉编译。已有安装包时，可直接查看[安装与卸载](#安装与卸载)。

## 选择构建方式

| 目标 | 命令 | `release/` 中的产物 |
| --- | --- | --- |
| 为当前主机构建安装包 | `npm run desktop:build:linux` | 一个 DEB 和一个 RPM |
| 在 x64 上构建两种架构 | `npm run desktop:build:linux:all` | 两个 DEB 和两个 RPM |
| 为当前主机构建便携版 | `npm run tauri:build:linux:appimage` | 一个 AppImage |
| 为当前主机构建全部格式 | `npm run tauri:build:linux` | 先生成 DEB 和 RPM，再尝试可选的 AppImage |

**构建前请先另存需要保留的旧包。** [发布脚本](scripts/build-release.mjs)默认清空 `release/`。要在保留其他安装包的同时追加 AppImage，可执行 `npm run tauri:build:linux:appimage -- --keep-release`。新产物仍会覆盖同名文件。

运行 `uname -m` 查看主机架构。选择媒体工具、检查安装包时，请按**目标架构**查表。

| 主机或目标 CPU | 文件名后缀 | Rust 目标 | DEB | RPM | FFmpeg 目录 |
| --- | --- | --- | --- | --- | --- |
| `x86_64` | `x64` | `x86_64-unknown-linux-gnu` | `amd64` | `x86_64` | `linux_x64` |
| `aarch64` | `arm64` | `aarch64-unknown-linux-gnu` | `arm64` | `aarch64` | `linux_arm64` |

首次构建请先[准备主机环境](#准备主机环境)并[恢复 FFmpeg](#ffmpeg-与开发运行)。在 x64 上制作 ARM64 安装包还需要[准备 ARM64 交叉编译环境](#arm64-交叉编译)。[AppImage](#appimage) 的打包工具需要执行目标程序，请在对应架构的 Linux 主机上构建。

## 准备主机环境

安装 [Tauri 原生依赖](https://v2.tauri.app/start/prerequisites/)和打包工具。以下以 Ubuntu 26.04 为例。如果已通过版本管理器安装 Node.js 或 Rust，可省略对应的 `nodejs npm` 或 `rustup`。请使用稳定版 Rust 和项目所用 Vite 支持的 Node.js，例如 22.x 系列的 22.12 及以上版本或 Node.js 24。

```bash
sudo apt update
sudo apt install git git-lfs nodejs npm rustup build-essential pkg-config curl wget file binutils rpm rpm2cpio cpio \
  libgtk-3-dev libwebkit2gtk-4.1-dev libssl-dev libdbus-1-dev libxdo-dev \
  libayatana-appindicator3-dev librsvg2-dev
```

在新配置的 x64 主机上，选择稳定版工具链并安装本机目标。ARM64 主机请将下方 Rust 目标替换为 `aarch64-unknown-linux-gnu`。

```bash
rustup default stable
rustup target add x86_64-unknown-linux-gnu
npm install
```

开发、编译和打包都使用普通账户。只有安装或卸载系统软件包时需要管理员权限。

## FFmpeg 与开发运行

在 Git 工作副本中下载需要的 Linux 媒体工具。下例同时恢复两种架构。只构建一种架构时，可在两条命令中去掉另一架构的目录，保留打包所需的源码包。

```bash
git lfs install --local
git lfs pull --include="src-tauri/vendor/ffmpeg/self-built/linux_x64/*,src-tauri/vendor/ffmpeg/self-built/linux_arm64/*,src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz" --exclude=""
file src-tauri/vendor/ffmpeg/self-built/linux_{x64,arm64}/{ffmpeg,ffprobe}
```

输出应为 x86-64 或 AArch64 的 ELF 可执行文件。若 `file` 显示文本，请先处理 Git LFS 指针。正式包只包含项目自行编译的 `ffmpeg` 和 `ffprobe` 两个媒体工具。打包脚本在本地核对目标架构、哈希值、构建参数和[完整对应源码](scripts/ffmpeg/README.md)，无需执行目标程序。

```bash
npm run desktop:dev
```

打开**诊断**页核对工具路径和哈希值。开发版直接读取工作副本中的 `src-tauri/vendor/ffmpeg/self-built/<platform>/`，缺少此目录时可使用 `src-tauri/vendor/ffmpeg/<platform>/` 下的原件。启动器会临时创建桌面入口和图标，在正常退出时清理。验证安装包前先退出开发版，避免单实例机制重新打开开发窗口。

## ARM64 交叉编译

在 Ubuntu 26.04 x64 上首次制作 ARM64 的 DEB 或 RPM 前，执行以下命令。只构建本机架构时可跳过本节。

```bash
rustup target add aarch64-unknown-linux-gnu
bash scripts/prepare-linux-arm64.sh
```

[准备脚本](scripts/prepare-linux-arm64.sh)从主机配置的 Ubuntu 软件源下载交叉编译器，并使用独立的 APT 数据库和 Ubuntu 归档密钥环，从清华大学 Ubuntu Ports 镜像下载 ARM64 依赖。软件包在本地解包，系统软件源、外来架构设置及宿主开发库保持不变。此流程无需 Docker 或 QEMU。

请保留 `temp/linux-arm64/toolchain/` 和 `temp/linux-arm64/sysroot/`。发布脚本只为 ARM64 交叉构建设定对应的链接器和 pkg-config 路径。项目清理命令会保留这两个目录。需要离线核对目标开发库时，在项目根目录执行以下命令。

```bash
sysroot="$PWD/temp/linux-arm64/sysroot"
PKG_CONFIG_PATH= PKG_CONFIG_SYSROOT_DIR="$sysroot" \
  PKG_CONFIG_LIBDIR="$sysroot/usr/lib/aarch64-linux-gnu/pkgconfig:$sysroot/usr/share/pkgconfig" \
  pkg-config --print-errors --modversion 'glib-2.0 >= 2.70' 'gio-2.0 >= 2.70' 'gobject-2.0 >= 2.70' 'gdk-3.0 >= 3.22' gtk+-3.0 webkit2gtk-4.1 dbus-1
```

## DEB 和 RPM

在 Linux 上，`npm run desktop:build` 和 `npm run desktop:build:linux` 默认构建本机架构的 [DEB](https://v2.tauri.app/distribute/debian/) 和 [RPM](https://v2.tauri.app/distribute/rpm/)，无需准备 AppImage 工具。按目标选择一条命令即可。

| 产物 | x64 | ARM64 |
| --- | --- | --- |
| DEB 和 RPM | `npm run desktop:build:linux:x64` | `npm run desktop:build:linux:arm64` |
| 仅 DEB | `npm run tauri:build:linux:deb:x64` | `npm run tauri:build:linux:deb:arm64` |
| 仅 RPM | `npm run tauri:build:linux:rpm:x64` | `npm run tauri:build:linux:rpm:arm64` |

也可以使用等效的安装包命令 `npm run tauri:build:linux:installers:x64` 和 `npm run tauri:build:linux:installers:arm64`。准备好两种目标架构后，执行以下命令生成四个安装包。

```bash
npm run desktop:build:linux:all
```

脚本先构建 x64，再构建 ARM64。每个架构调用一次 Tauri，传入 `--bundles deb,rpm` 和对应的 Rust 目标。两个格式都成功后，才会把该架构的产物复制到 `release/`。如果 ARM64 阶段失败，已完成的 x64 安装包仍会保留。

```text
release/
├── privacy-watermark-codec-linux-x64.deb
├── privacy-watermark-codec-linux-x64.rpm
├── privacy-watermark-codec-linux-arm64.deb
└── privacy-watermark-codec-linux-arm64.rpm
```

若要清理后重新构建，请先另存安装包，再执行 `npm run clean` 和 `npm install`，最后执行所选打包命令。清理时也会删除 Rust 和 AppImage 的构建缓存。

## AppImage

在目标架构的 Linux 主机上构建。Ubuntu 还需要安装以下工具，其中 GStreamer 软件包提供 `gst-inspect-1.0` 和 `appsink` 插件。

```bash
sudo apt install patchelf binutils file dpkg-dev gpgv patch ninja-build gstreamer1.0-tools gstreamer1.0-plugins-base
```

下面前两条命令可选，分别用于检查本地工具和网络连接、预取 AppImage 打包工具。最后一条命令生成 x64 AppImage 并保留其他安装包。

```bash
npm run tauri:build:linux:appimage:diagnose
npm run tauri:build:linux:appimage:prefetch
npm run tauri:build:linux:appimage:x64 -- --keep-release
```

ARM64 主机可执行 `npm run tauri:build:linux:appimage:arm64 -- --keep-release`。要生成**单架构的全部格式**，请在对应主机上运行 `npm run tauri:build:linux:x64:all` 或 `npm run tauri:build:linux:all:arm64`。如果可选的 AppImage 阶段失败，已完成的 DEB 和 RPM 仍会保留。单独构建 AppImage 时，失败会直接返回错误。

### GTK 补丁与构建缓存

打包脚本按固定提交下载 GTK 和 GStreamer 插件，核对 SHA-256 后在构建副本上应用 [linuxdeploy 补丁](scripts/linuxdeploy.patch)。GTK 插件通过 `pkg-config --variable=giomoduledir gio-2.0` 定位本机的 GIO 模块。装有多种架构开发库时，检查该命令输出是否对应构建架构。随包的 `libgiognutls.so` 使用 `$APPDIR/usr/lib/gio/modules`，启动脚本无需访问构建机目录。

当 Ubuntu 宿主机的 `libgtk-3-0t64` 版本为 `3.24.52-0ubuntu1` 且目标架构与本机一致时，首次打包 AppImage 会自动运行 [GTK 准备脚本](scripts/prepare-appimage-gtk.sh)。脚本下载同版本 Ubuntu 源码、[GNOME 官方键盘无障碍补丁](https://github.com/GNOME/gtk/commit/e6372d2923d04bb2bdc88fa526ca57704ca2664a)和构建工具，校验源码及补丁的哈希，再用 Meson 和 Ninja 编译独立的 GTK 库。只有 AppImage 使用该库，宿主机的 GTK 和无障碍设置保持不变。

解包前，`dpkg-source` 必须使用[该版本的上传者公钥](scripts/gtk-3.24.52-0ubuntu1.asc)验证 `.dsc` 签名。公钥指纹为 `BC27F8FEF77F7207A7BA08BE0D0246F38220EDA6`。验证只用于这次源码解包，不修改系统或用户钥匙环。

`prefetch` 只预取 AppImage 打包工具。首次编译 GTK 仍需联网，并需要 `curl`、C 编译工具链和 GTK 3 开发头文件。后续构建会复用缓存。

| 位置 | 内容 |
| --- | --- |
| `target/.tauri/gtk-3.24.52-e6372d29/<arch>/libgtk-3.so.0` | 对应 `x64` 或 `arm64` 的补丁版 GTK |
| `target/.tauri/pwc-appimage-tools/` | 按架构缓存的 AppImage 工具和按哈希缓存的插件原件 |
| `target/.tauri/` | 已应用补丁的 linuxdeploy 插件脚本 |

`npm run clean` 和 `npm run clean:rust` 会删除这些缓存。下次打包 AppImage 时会重新下载工具，受影响的主机也会重新编译 GTK。`npm run clean:release` 会保留这些缓存。

## 安装包检查

双架构构建完成后，可在不安装或运行包内程序的情况下检查元数据和文件。只构建一种架构或格式时，保留对应的循环项和命令即可。子 Shell 退出时会清理临时解包目录。

```bash
(
  set -euo pipefail
  scratch=$(mktemp -d)
  trap 'rm -rf -- "$scratch"' EXIT
  node -p "require('./package.json').version"
  for arch in x64 arm64; do
    base="$PWD/release/privacy-watermark-codec-linux-$arch"
    dpkg-deb -f "$base.deb" Package Version Architecture Depends
    dpkg-deb -c "$base.deb"
    rpm --dbpath "$scratch/rpmdb" -qp --qf '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' "$base.rpm"
    rpm --dbpath "$scratch/rpmdb" -qpR "$base.rpm"
    rpm --dbpath "$scratch/rpmdb" -qpl "$base.rpm"
    dpkg-deb -x "$base.deb" "$scratch/deb-$arch"
    mkdir "$scratch/rpm-$arch"
    (cd "$scratch/rpm-$arch" && rpm2cpio "$base.rpm" | cpio -id --quiet --no-absolute-filenames)
  done
  find "$scratch" -type f \( -name privacy-watermark-codec -o -name ffmpeg -o -name ffprobe -o -name ffplay \) -exec file {} +
)
```

将版本号与 `package.json` 对照，RPM 还会包含打包修订号。检查每个 ELF 文件的架构是否与包头一致，并确认包内有 `/usr/bin/privacy-watermark-codec`、`com.privacywatermark.codec.desktop`、hicolor 图标、AppStream 元数据、`vendor/ffmpeg/manifest.json`，且仅含目标架构的 Linux 媒体工具目录。该目录应只有 `ffmpeg` 和 `ffprobe`，出现 `ffplay` 表示打包有误。

## 安装与卸载

按发行版和 CPU 选择对应格式。以下示例使用 x64，ARM64 主机请将文件名中的 `x64` 换为 `arm64`。卸载示例会从安装包查询包名，请保留对应文件。

**Ubuntu / Debian**

```bash
sudo apt install ./release/privacy-watermark-codec-linux-x64.deb
```

**Fedora**

```bash
sudo dnf install ./release/privacy-watermark-codec-linux-x64.rpm
```

**AppImage**

```bash
chmod u+x ./release/privacy-watermark-codec-linux-x64.AppImage
./release/privacy-watermark-codec-linux-x64.AppImage
```

**从空 `PATH` 启动**

DEB 和 RPM 的主程序在启动 GTK 前补充系统命令目录，供文件选择器调用 `bwrap` 等工具。AppImage 的 `AppRun` 用 `/bin/bash` 启动。媒体处理始终按包内清单使用绝对路径。应用对子进程环境的调整不会更改当前终端的 `PATH`。

官方 AppImage 运行时先挂载镜像，再执行 `AppRun`。若启动器清空了 `PATH`，挂载时需用 `FUSERMOUNT_PROG` 指定本机 FUSE 辅助程序的绝对路径。以下命令任选其一。第二条适用于无法挂载 FUSE 的环境。

```bash
PATH= FUSERMOUNT_PROG=/usr/bin/fusermount3 ./release/privacy-watermark-codec-linux-x64.AppImage
PATH= ./release/privacy-watermark-codec-linux-x64.AppImage --appimage-extract-and-run
```

通过包管理器安装后，用普通账户从桌面菜单启动应用。请在目标发行版上确认实际运行情况，尤其要注意旧版 glibc 或 WebKitGTK 的兼容性。卸载前先退出应用，只执行对应格式的卸载命令。AppImage 退出后直接删除下载的文件即可。

```bash
sudo apt remove "$(dpkg-deb -f ./release/privacy-watermark-codec-linux-x64.deb Package)"
```

```bash
sudo dnf remove "$(rpm -qp --qf '%{NAME}' ./release/privacy-watermark-codec-linux-x64.rpm)"
```

## 运行时验收

打开**诊断**页，分别核对 `ffmpeg` 和 `ffprobe` 的版本、实际路径、期望及实际 SHA-256。验证已发布版本时，还可使用「FFmpeg 许可与源码」中的文件名和 SHA-256 核对同一 GitHub Release 的源码附件。

| 运行方式 | 预期位置 |
| --- | --- |
| 开发版 | 工作副本中的 `src-tauri/vendor/ffmpeg/self-built/<platform>/` |
| DEB 或 RPM | `/usr/lib/Privacy Watermark Codec/vendor/ffmpeg/<platform>/` |
| AppImage | 可写数据目录中的 `PrivacyWatermarkCodecData/ffmpeg-cache/<platform>/` |

`<platform>` 为 `linux_x64` 或 `linux_arm64`。打包 AppImage 时，脚本在构建目录生成 `.pwcbin` 编码副本，避免 linuxdeploy 改写 ELF 原件。以只读方式挂载时，应用默认把工具还原到 `~/.local/share/privacy-watermark-codec/PrivacyWatermarkCodecData/ffmpeg-cache/` 下。缓存文件的 SHA-256 匹配后可直接复用。即使源码目录和系统 FFmpeg 同时存在，正式版也应使用包内资源。

## 常见问题

- **ARM64 找不到 GLib、GTK 或 WebKitGTK** — 按[交叉编译步骤](#arm64-交叉编译)使用目标 pkg-config 路径检查 sysroot，避免混入主机的 x64 开发库。
- **缺少 AppImage 工具或插件** — 运行 `npm run tauri:build:linux:appimage:diagnose`。缺少 `appsink` 时，在主机执行 `gst-inspect-1.0 appsink`，再确认包内存在 `usr/lib/gstreamer-1.0/libgstapp.so`。项目已启用 `bundleMediaFramework`。
- **下载失败** — 构建脚本会通过本机临时镜像向 Tauri 提供缓存的工具。使用可信的发行附件镜像时，替换下面的示例域名，并保留模板外的引号。镜像模板用于发行附件，GTK 源码仍由准备脚本独立下载。
- **AppStream 警告或打包日志过长** — 查看 `target/<rust-target>/release/pwc-appimage-build.log`。构建时已设置 `LDAI_NO_APPSTREAM=1`，跳过可选校验，DEB 和 RPM 仍保留系统元数据。仅在排错时使用下方详细日志命令。
- **挂载被拒绝** — 先尝试从普通桌面会话启动。如需单独验证解包运行模式，可执行 `./release/privacy-watermark-codec-linux-x64.AppImage --appimage-extract-and-run`。在可写临时目录中运行时，缓存位置可能不同。
- **Dock 仍显示旧图标** — 先取消固定旧图标，再运行 `npm run linux:desktop:cleanup` 或 `npm run tauri:dev:cleanup`，然后重新启动。两个命令只清理项目管理的开发入口。已安装系统包时，可刷新桌面缓存或重新登录。

```bash
PWC_APPIMAGE_TOOLS_MIRROR_TEMPLATE='https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset>' npm run tauri:build:linux:appimage:prefetch
TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE='https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset>' npm run tauri:build:linux:appimage:x64
PWC_APPIMAGE_VERBOSE=1 npm run tauri:build:linux:appimage:x64
```
