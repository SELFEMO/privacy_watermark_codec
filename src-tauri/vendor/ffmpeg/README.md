# FFmpeg · 内置媒体工具与对应源码

[English](#english) · [许可声明 / Notice](LICENSE.txt) · [GPLv3](licenses/GPL-3.0.txt) · [构建说明 / Build guide](../../../scripts/ffmpeg/README.md)

## 使用与获取

应用安装包内置当前平台的 `ffmpeg` 和 `ffprobe`。安装后即可离线处理本地图片和视频，无需另装播放器、设置 PATH 或首次联网下载。Apple 芯片 Mac 请选择 ARM64 版，Intel Mac 请选择 x64 版。

**自编译版本的源码包名为 `ffmpeg-corresponding-source-8.1.4.tar.xz`。** 在 [GitHub Releases](https://github.com/SELFEMO/privacy_watermark_codec/releases) 选择与应用相同的发行版本，从安装包旁的 Assets 获取，按应用“诊断”所示的 SHA-256 核对。若从工作副本获取，请用 Git LFS 取回 [source/ 下的归档](source/ffmpeg-corresponding-source-8.1.4.tar.xz)。源码和重建脚本供查看、修改和重建使用。运行软件不需要下载源码。

原 [v2.0.1](https://github.com/SELFEMO/privacy_watermark_codec/releases/tag/release-v2.0.1) 使用其他第三方构建。其[历史资料与已知缺项](history/v2.0.1/README.md)单独存放。本页的自编译归档只对应下面的工具，不能用作旧版原件的源码证明。

## English

The installer supplies the matching `ffmpeg` and `ffprobe` executables. Processing local media works offline without a separate installation, a PATH change or a first-run download. Apple silicon and Intel Macs use separate native packages.

For releases containing the self-built tools, select the matching [GitHub Release](https://github.com/SELFEMO/privacy_watermark_codec/releases) and download **`ffmpeg-corresponding-source-8.1.4.tar.xz`** from Assets alongside the installer. Compare its SHA-256 with Diagnostics. A Git LFS checkout also includes [the archive](source/ffmpeg-corresponding-source-8.1.4.tar.xz) and [its digest](source/bundle.json). Source downloads are optional for application users.

The original v2.0.1 release used different third-party binaries. See the [historical record](history/v2.0.1/README.md) for that release and its outstanding source gaps. These new sources cover only the self-built tools.

## 来源与构建 / Source and build records

| 系统 / System | x64 | ARM64 | 工具链 / Toolchain |
| --- | --- | --- | --- |
| macOS | [Intel](distribution/macos_x64.json) | [Apple silicon](distribution/macos_arm64.json) | Apple Clang |
| Windows | [x64](distribution/windows_x64.json) | [ARM64](distribution/windows_arm64.json) | LLVM-MinGW, UCRT |
| Linux | [x64](distribution/linux_x64.json) | [ARM64](distribution/linux_arm64.json) | Zig, musl |

- **输入 / Inputs** · [FFmpeg 8.1.4](https://ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz), [x264](https://code.videolan.org/videolan/x264/-/tree/b35605ace3ddf7c1a5d67a2eb553f034aef41d55), [dav1d 1.5.5](https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/), [zlib 1.4](https://zlib.net/fossils/zlib-1.4.tar.gz). [版本锁 / Source lock](../../../scripts/ffmpeg/sources.lock.json) · [依赖与许可 / Dependencies and licenses](distribution/dependencies.json).
- **构建 / Compilation** · 所有目标共用[构建配方](../../../scripts/ffmpeg/build.sh)。每份记录列出原件哈希、工具配置和适用许可。若 macOS 打包补签，运行清单会同时记录原件和签名后文件的摘要。The same recipe builds all targets. The records identify the originals, configuration and licenses. If macOS packaging signs a tool, the runtime manifest also retains its original hash.
- **打包 / Packaging** · 正式打包只读取 `self-built/<platform>/`，并核对本地对应源码包。保留的旧版工具和 `ffplay` 不会随包分发。Release packaging uses only the registered pair for the selected architecture and verifies the local source bundle. The original vendor tools and ffplay stay outside the installers.
