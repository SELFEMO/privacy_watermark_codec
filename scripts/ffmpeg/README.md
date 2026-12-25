# Rebuilding the bundled FFmpeg tools · 重建内置媒体工具

These instructions apply to the two self-built programs in each of the six target directories. They do not describe the old third-party binaries distributed in v2.0.1. Users of a packaged application need **no** compiler, extra player, PATH changes or network download to process local videos.

下面的步骤用于重建六个目标的 `ffmpeg` 和 `ffprobe`。使用已安装的应用处理本地视频，无需另装媒体插件、配置 PATH 或联网。v2.0.1 使用的旧版第三方文件另有历史记录。

## Source inputs · 源码输入

Use an Apple silicon Mac with the Xcode command line tools, macOS SDK, Bash, Node.js 22.12+ or 24+, Python 3, pkg-config, NASM, Meson, Ninja and tar with XZ support. The build uses Apple Clang for the two Mac targets, LLVM-MinGW for Windows and Zig with musl for Linux. The native Mac and cross builds all use the same four media source archives. Each target records its actual tool versions and configure flags in `build-info.txt`.

在 Apple 芯片 Mac 上准备 Xcode 命令行工具和 macOS SDK、Bash、Node.js、Python 3、pkg-config、NASM、Meson、Ninja 与支持 XZ 的 tar。在仓库根目录或解开的源码包根目录执行。实际版本见各目标的 `build-info.txt`。构建工具仅供开发者使用。

- **Release source archive / 已下载对应源码包** — extract the outer archive, enter its root and keep `temp/ffmpeg/sources/` and `temp/ffmpeg/runtime-sources/` intact. The upstream sources are included. 解开外层归档后保留两个源码目录，跳过获取源码的命令。
- **Git checkout / 使用项目仓库** — run `node scripts/ffmpeg/sources.mjs fetch` to fetch the pinned inputs into those two directories. The command checks the digests in [sources.lock.json](sources.lock.json). 仓库构建时先获取锁定的上游源码并核对摘要。

The original archives are preserved. Project-specific build options and cross compiler wrappers are in [build.sh](build.sh) and [cross.sh](cross.sh). The lock file identifies the four upstream archives and the sources for the cross runtimes. For Windows this includes the LLVM project, LLVM-MinGW scripts and MinGW-w64. For Linux the Zig source archive contains musl in `lib/libc/musl` and the compiler runtime in `lib/compiler_rt`. Native OS frameworks and SDKs are supplied by the developer's system.

原始源码归档未作替换。项目编译参数、必要的编译器包装脚本均随附。Windows 运行库源码在 LLVM、LLVM-MinGW、MinGW-w64 的归档内。Linux 的 musl 和编译运行库源码在 Zig 归档内。操作系统框架和 SDK 由构建机提供。

## Build · 编译

The Mac build used NASM 2.16.03, Meson 1.9.1 and Ninja 1.13.0. The following is an example of preparing an isolated Python environment. NASM and pkg-config must be on PATH. If you already have a suitable local toolchain, skip installation. To prepare the Windows and Linux compilers once, run the last command on a connected build machine. It downloads checksum-pinned tools into the project without changing system settings.

可在独立 Python 环境准备构建工具。NASM 和 pkg-config 需在 PATH 中。已有工具时跳过安装。最后一行只在首次准备 Windows、Linux 交叉工具链时需要联网，编译过程本身不下载源码。

```sh
python3 -m venv temp/ffmpeg/tools/venv
temp/ffmpeg/tools/venv/bin/python -m pip install meson==1.9.1 ninja==1.13.0
bash scripts/ffmpeg/cross.sh fetch
```

Choose one target or run all six. Compilation writes to `temp/ffmpeg/build/<platform>/` and `temp/ffmpeg/out/<platform>/` only. The outputs are the two CLI executables and their build record. The existing application and installers are untouched.

选择单个目标或依次构建全部目标。产物写入 `temp/ffmpeg/out/<platform>/`。无需 Git 提交、标签或桌面应用打包步骤。

```sh
for platform in macos_arm64 macos_x64 windows_x64 windows_arm64 linux_x64 linux_arm64
do
  bash scripts/ffmpeg/build.sh "$platform" || exit 1
done
```

FFmpeg uses the built-in media formats plus x264 for lossless RGB H.264, dav1d for AV1 input and zlib for PNG. The configuration disables automatic external library detection, network protocols, SDL and ffplay. The app copies compatible audio tracks. The Intel build runs natively on Intel Macs and the ARM64 build runs natively on Apple silicon.

水印视频的输出仍使用 `libx264rgb`、`rgb24` 和 `-crf 0`，保留原时间戳处理和音轨复制逻辑。Apple 芯片与 Intel 各自使用原生程序。各目标的配置、工具链和文件摘要可用于复核构建，SDK 或工具版本差异可能改变二进制摘要。

## Maintainer handoff · 维护者交付

Only in the app repository, register the two verified files from each target, then create the shared corresponding source archive. The registration step replaces only the indicated self-built target and its record. The original vendor executables, including ffplay, are left alone.

在应用仓库中，核对目标后登记各自的两件工具与编译信息。所有目标就绪后再生成共用源码归档。只替换已选自编译目标及其记录，保留原目录中的文件。

```sh
for platform in macos_arm64 macos_x64 windows_x64 windows_arm64 linux_x64 linux_arm64
do
  node scripts/ffmpeg/sources.mjs install "$platform" || exit 1
done
node scripts/ffmpeg/sources.mjs archive
```

Release builds verify the package inputs against the lock, the recipes, the registered binaries and `src-tauri/vendor/ffmpeg/source/bundle.json`. The shared archive stays outside installers. Upload that file with each new release that distributes these binaries, link it next to the installers and run `npm run ffmpeg:check-release -- release-vX.Y.Z` against the draft. Keep the archive available for the distributed binaries. Do not apply this source archive to the older v2.0.1 release.

正式打包核对锁文件、编译配方、登记的两个原件和源码归档。安装包无需携带大体积源码。每次分发这些二进制时，需在同一版草稿中附上 `source/bundle.json` 指定的源码归档，在下载说明中标明获取位置，并在公开前执行上述草稿检查。该归档仅对应本次自编译的工具，不适用于旧版 v2.0.1。
