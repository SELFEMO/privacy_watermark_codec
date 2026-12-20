# Privacy Watermark Codec

**Version 2.0.1** | [English](README.md) | [简体中文](README.zh-CN.md) | [Wiki · User guide](https://github.com/SELFEMO/privacy_watermark_codec/wiki/Getting-Started)

Privacy Watermark Codec is a local-first desktop app for invisible privacy watermarking. It embeds encrypted watermark text into images or videos, extracts the watermark with the matching key file or custom password, and reports likely tampering with perceptual fingerprints.

> The app is built with Tauri, Vue, and Rust. Media files, passwords, and key files stay on the local machine.

## AI development notice

This project was implemented with AI-assisted programming. Before public release or production use, review the code, test the target platforms, verify the watermark behavior with your own sample set, and confirm all third-party binary licenses.

## What it does

- Encodes a single image, a batch of images, or a video.
- Decodes watermarked images and videos.
- Supports independent keys, one shared batch key, and custom-password mode.
- Uses PBKDF2-HMAC-SHA256 for key derivation and ChaCha20-Poly1305 for encrypted payloads.
- New encoding uses three-level Haar-pyramid DWT-QIM with interleaved BCH codewords. Historical DWT-QIM profiles, DCT files, and existing keys remain readable. Interleaving spreads crop losses across codewords; recovery still requires a validated full header and authenticated encrypted payload.
- Uses O(n log n) timeline sequence alignment during video decoding to report inserted, deleted, replaced, duplicated, and out-of-order frames with actual/original frame ranges.
- Standard recovery has a 10-second budget; individual failures can be retried with a 60-second deep budget. Padding boundaries, block spectra from separated windows, pixel phase, and origin constraints guide recovery. Timeouts, missing validated headers, damaged payloads, and credential errors are distinct. See the actual passes and failures in [VALIDATION.md](VALIDATION.md); arbitrary resampling is not guaranteed to survive.
- Reports global tamper status and suspicious regions from perceptual fingerprints.
- Scans unknown images for this project watermark header and common privacy or AI metadata traces.
- Provides Chinese and English UI text, shared task progress across tabs, confirmed cancellation, removable imported files, and 50 results per page.
- An independent periodic synchronization pilot is implemented experimentally and remains disabled by default because independent recovery tests did not pass. Quality and authentication gates are unchanged. New encodes require the updated reader; historical encodes remain supported.
- Every “Choose…” area supports both clicking and native drag-and-drop; media folders are recursively filtered and appended, while output-folder and key zones validate the dropped path type.
- Adds grouped Windows image context-menu actions when installed through the Windows installer.

## Installation

### macOS disk image

Download the DMG for your Mac from [GitHub Releases](https://github.com/SELFEMO/privacy_watermark_codec/releases). Choose `arm64` for Apple silicon or `x64` for Intel. Open the disk image and follow the arrow to drag **Privacy Watermark Codec** into Applications. Eject the image when the copy finishes.

### Homebrew on macOS and Linux

<p><a href="https://github.com/SELFEMO/homebrew-tap"><img src="docs/assets/selfemo-brew-tap.svg" width="36" height="36" align="middle" alt=""> <strong>SELFEMO Homebrew Tap</strong></a> · <a href="https://github.com/SELFEMO/homebrew-tap/blob/main/Casks/privacy-watermark-codec.rb">Privacy Watermark Codec Cask</a></p>

The Cask supports ARM64 and x64 on both platforms. It uses a DMG on macOS and extracts the app from a DEB on Linux, where GTK 3 and WebKitGTK 4.1 are required. The updated Cask checks the GitHub Release SHA-256 for each platform and architecture. See the linked Cask for the version and checksums currently deployed.

Install

```shell
brew install --cask selfemo/tap/privacy-watermark-codec
```

Upgrade

```shell
brew upgrade --cask selfemo/tap/privacy-watermark-codec
```

Uninstall

```shell
brew uninstall --cask selfemo/tap/privacy-watermark-codec
```

If Homebrew asks for trust, review the source before running `brew trust --cask selfemo/tap/privacy-watermark-codec`. Keep using Homebrew to upgrade an existing Cask installation to avoid mixing package managers.

### First launch on macOS

New builds use ad-hoc signing without Apple Developer ID or notarization. Older disk images may have different signatures. If macOS cannot verify the developer, confirm the source and integrity first. Then follow [Apple’s instructions](https://support.apple.com/en-us/102445) to choose **Open Anyway** for this app under System Settings → Privacy & Security.

If macOS reports that the app is damaged, stop and check the CPU architecture and the downloaded file’s SHA-256 against that specific release asset. Check the app resources and embedded executables for changes. Run `codesign --verify --deep --strict --verbose=2 "/Applications/Privacy Watermark Codec.app"` and keep system protections enabled if verification fails.

## Repository layout

```text
privacy-watermark-codec/
├─ src/                         Vue frontend
├─ src/components/              UI components and brand mark
├─ src-tauri/                   Tauri shell, commands, packaging config, video orchestration
├─ src-tauri/icons/             App icons
├─ src-tauri/linux/             Linux desktop entries, package hooks, and AppImage helpers
├─ src-tauri/macos/             Bilingual DMG installation background
├─ src-tauri/vendor/ffmpeg/     Bundled FFmpeg files and generated manifest
├─ src-tauri/windows/           NSIS installer hooks
├─ crates/watermark-core/       Rust watermark, crypto, key, scan, and tamper core
├─ scripts/                     Development, release, FFmpeg, and AppImage helper scripts
├─ docs/                        Dependency-free bilingual GitHub Pages site
└─ .github/workflows/           Release workflow
```

## GitHub Pages

The static product site lives in `docs/` and can be published directly with GitHub Pages by selecting **Deploy from a branch**, the default branch, and the `/docs` folder. The page is dependency-free, supports Chinese/English and light/dark themes, and reads public release assets from GitHub with a static releases-page fallback.

## Prerequisites

Building from source requires Node.js (including npm), Rust, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.

On Linux hosts, AppImage packaging also needs these commands:

```Shell
sudo apt install patchelf binutils file
```

### Windows build prerequisites

Prebuilt Windows installers do not require Rust or MSVC. To build from source on Windows x64, follow these steps.

1. In [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/), select **Desktop development with C++**. Include the **MSVC x64/x86 build tools** and a **Windows SDK** (tested with the Windows 11 SDK). The full Visual Studio IDE is optional.
2. Select the MSVC toolchain (`x86_64-pc-windows-msvc`) when installing Rust with [rustup](https://rustup.rs/). Running the development build also requires the [WebView2 Runtime](https://v2.tauri.app/start/prerequisites/#webview2).
3. Use Git LFS to [restore the FFmpeg binaries](#clone-and-restore-large-ffmpeg-files) for each target architecture.

To [build for ARM64 from x64](https://v2.tauri.app/distribute/windows-installer/#building-for-32-bit-or-arm), also select **MSVC Build Tools for ARM64/ARM64EC** in Visual Studio Installer. Add the Rust target once per toolchain before running an ARM64 build or the dual-architecture command `npm run desktop:build:windows:all`.

```bat
rustup target add aarch64-pc-windows-msvc
```

## Clone and restore large FFmpeg files

Recommended clone flow:

```Shell
git clone https://github.com/SELFEMO/privacy_watermark_codec.git
cd privacy_watermark_codec
```

If FFmpeg binaries are stored through Git LFS, restore them after cloning:

```Shell
git lfs install
git lfs pull
```

If `git lfs` is unavailable on Ubuntu or Debian:

```Shell
sudo apt update
sudo apt install -y git-lfs
git lfs install
git lfs pull
```

A GitHub source ZIP may not include Git LFS binary objects. Use a full clone or a release source package when you need a build-ready tree.

## FFmpeg assets

Video features require `ffmpeg` and `ffprobe`. The project reads bundled files from:

```text
src-tauri/vendor/ffmpeg/
```

Minimum expected layout:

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

> `ffplay` can be present but is not required for watermark encoding or decoding.

After adding or replacing FFmpeg files, refresh the manifest:

```Shell
npm run ffmpeg:manifest
```

On macOS and Linux, ensure runtime files are executable:

```Shell
chmod +x src-tauri/vendor/ffmpeg/linux_x64/ffmpeg src-tauri/vendor/ffmpeg/linux_x64/ffprobe
chmod +x src-tauri/vendor/ffmpeg/linux_arm64/ffmpeg src-tauri/vendor/ffmpeg/linux_arm64/ffprobe
chmod +x src-tauri/vendor/ffmpeg/macos_x64/ffmpeg src-tauri/vendor/ffmpeg/macos_x64/ffprobe
chmod +x src-tauri/vendor/ffmpeg/macos_arm64/ffmpeg src-tauri/vendor/ffmpeg/macos_arm64/ffprobe
```

## Build cache cleanup

Remove all disposable build outputs and caches manually:

```Shell
npm run clean
```

Use a narrower cleanup scope when needed:

```Shell
npm run clean:frontend
npm run clean:rust
npm run clean:release
```

The default cleanup removes frontend `dist`/Vite caches, Cargo `target` directories, Tauri temporary directories, and the `release` package directory. It preserves `node_modules` and the bundled media tools under `src-tauri/vendor/ffmpeg`.

The existing `desktop:dev` and `desktop:build` commands, frontend builds, and Tauri builds preserve incremental caches instead of cleaning Cargo before every compilation. Release scripts only prepare distribution output. Use the explicit clean commands above when needed; `cargo build` and `cargo test` do not require a clean first.

For a complete clean build, use this single command in Windows CMD, Windows PowerShell, or PowerShell:

```Shell
npm run desktop:build:clean
```

For a complete clean followed by development startup, use `npm run desktop:dev:clean`. Both commands run `npm run clean`, then `npm install --registry=https://registry.npmmirror.com`, then the existing desktop build or development entry point. The cleanup scope is the same as described above. Any failed step stops the workflow immediately and preserves its exit code, so installation or build does not continue after an earlier failure. The workflow passes arguments directly to the npm CLI without shell separators; a command string containing semicolons can otherwise reach npm as a literal script name such as `clean;` in CMD.

If PowerShell's execution policy blocks `npm.ps1`, use `npm.cmd run desktop:build:clean` or `npm.cmd run desktop:dev:clean`; changing the system execution policy is unnecessary.

Preview the steps without cleaning, installing, or starting the desktop command, or pass build options to the existing build entry point:

```Shell
npm run desktop:build:clean -- --dry-run
npm run desktop:build:clean -- --arch x64
```

`--dry-run` is also available for `desktop:dev:clean`. Build arguments after npm's `--` are forwarded to the existing build entry point; the workflow consumes its own `--dry-run` option. An additional `--` passed to the workflow marks the start of arguments to forward verbatim.

## Development

Install frontend dependencies:

```Shell
npm install
```

Start the desktop app in development mode:

```Shell
npm run desktop:dev
```

`npm run desktop:dev` is the recommended desktop development entry point. `npm run tauri:dev` remains available with identical behavior for compatibility. Both commands preserve build caches, run environment preflight checks, generate the FFmpeg manifest, and then start Tauri.

The desktop launcher prefers `127.0.0.1:1420`. If that port is occupied or belongs to a Windows/Hyper-V excluded-port range, the launcher probes for a bindable port and uses a Tauri runtime configuration to synchronize the same address with both Vite and the WebView. The terminal prints the selected development URL, so `vite.config.ts` and `tauri.conf.json` do not need manual edits. Standalone `npm run dev` also allows Vite to choose another available port.

Linux development mode temporarily writes user-level desktop entries and hicolor icons before the Tauri window starts. This helps GNOME/Ubuntu Dock match the debug window to the real app icon. The wrapper removes those temporary files on normal exit.

If the terminal is killed or stale development icons remain, run either cleanup command from the project root:

```Shell
npm run tauri:dev:cleanup
npm run linux:desktop:cleanup
```

Both cleanup commands call the same script. They only remove project-managed temporary development entries and refresh desktop/icon caches; they do not uninstall `.deb` or `.rpm` packages.

## Packaging commands

Build the default bundle for the current platform:

```Shell
npm run desktop:build
```

`npm run desktop:build` is equivalent to `npm run tauri:build`. The `desktop:build:windows`, `desktop:build:macos`, and `desktop:build:linux` aliases are also available as simplified platform entry points.

### Windows

Choose one command per build. The script clears `release/` by default, so save any installers you want to keep first.

| Target | Installers | Command |
| --- | --- | --- |
| x64 + ARM64 | 2 × NSIS `.exe` | `npm run desktop:build:windows:all` |
| Host | NSIS `.exe` | `npm run tauri:build:windows` |
| x64 | NSIS `.exe` | `npm run tauri:build:windows:nsis:x64` |
| ARM64 | NSIS `.exe` | `npm run tauri:build:windows:nsis:arm64` |
| x64 | MSI `.msi` | `npm run tauri:build:windows:msi:x64` |
| ARM64 | MSI `.msi` | `npm run tauri:build:windows:msi:arm64` |
| Host | NSIS `.exe` + MSI `.msi` | `npm run tauri:build:windows:all` |
| x64 | NSIS `.exe` + MSI `.msi` | `npm run tauri:build:windows:all:x64` |
| ARM64 | NSIS `.exe` + MSI `.msi` | `npm run tauri:build:windows:all:arm64` |

`desktop:build:windows:all` builds x64 first, then passes `--keep-release` to the ARM64 build so both NSIS installers remain in `release/`.

Windows release builds generate a separate FFmpeg manifest for each target in `target/.tauri/ffmpeg/windows_x64/manifest.json` or `target/.tauri/ffmpeg/windows_arm64/manifest.json`. Each installer includes its target's manifest at `vendor/ffmpeg/manifest.json`, with the matching build information and SHA-256 hashes.

These builds leave `src-tauri/vendor/ffmpeg/manifest.json` and any local edits intact. `npm run desktop:dev` and `npm run ffmpeg:manifest` still refresh that file for the host platform.

The `tauri:build:windows:all` commands produce both NSIS and MSI for a single architecture. If you build MSI packages, make sure the [VBScript optional feature](https://v2.tauri.app/start/prerequisites/#vbscript-for-msi-installers) is enabled in Windows.

### macOS

On a Mac with a Finder desktop, `desktop:build`, `desktop:build:clean`, `desktop:build:macos`, and `tauri:build` produce both an `.app` and a `.dmg` for the host architecture. The build runs Tauri once per architecture and copies the pair into `release/` only after both artifacts are ready.

The first three commands below build only the `.app`. Commands ending in `:dmg` build both artifacts.

```Shell
npm run tauri:build:macos
npm run tauri:build:macos:x64
npm run tauri:build:macos:arm64
npm run tauri:build:macos:dmg
npm run tauri:build:macos:x64:dmg
npm run tauri:build:macos:arm64:dmg
```

#### Release for both architectures and update Homebrew

1. Set `HOMEBREW_TAP_TOKEN` in the app repository’s Actions secrets. Use a fine-grained token with Contents read and write access only to [SELFEMO/homebrew-tap](https://github.com/SELFEMO/homebrew-tap) and permission to push to its default branch.
2. Keep the npm, Rust app and `watermark-core` versions aligned with `src-tauri/tauri.conf.json`. Prepare both macOS Rust targets and their FFmpeg binaries, then run `npm run desktop:build:macos:all`. The build preserves valid upstream signatures, signs unsigned copies and generates the FFmpeg runtime manifest. Tauri signs the entire app. The build verifies it before creating the DMG, then mounts the image read-only to check signatures and runtime hashes.
3. Run `npm run desktop:build:linux:all` on Linux for both DEBs and RPMs. Save each platform’s outputs separately because builds clear `release/`. Inspect both disk images in Finder. The Windows workflow produces an Actions artifact that you can attach to the release.
4. Create a `release-vX.Y.Z` draft. Upload both `privacy-watermark-codec-macos-{arm64,x64}.dmg` files, both `privacy-watermark-codec-linux-{arm64,x64}.deb` files and any other installers under their original names. Wait for GitHub to finish uploading and supply each SHA-256 digest before publishing. No separate checksum file is required. Digests check file integrity and cannot establish publisher identity. For a preview, use `pre-release-vX.Y.Z` and select Prerelease.
5. On publication, the [Homebrew workflow](.github/workflows/homebrew.yml) checks the tagged source version and all four digests, then pushes only `Casks/privacy-watermark-codec.rb` to the tap’s `main` branch. If assets are missing, the previous Cask stays in place. After uploading, go to Actions → Update Homebrew Cask → Run workflow, select `main` and enter the published `release_tag` (for example, `release-v1.0.3`). An existing version can receive its first checksums. Downgrades and changes to pinned digests are rejected. Publish installer fixes as a new patch version.

### Linux stable installers

On Linux, `npm run desktop:build` and `npm run desktop:build:linux` build **DEB and RPM for the host architecture**. They do not run AppImage tooling. Before cross-compiling for ARM64 on Ubuntu 26.04 x64, run `rustup target add aarch64-unknown-linux-gnu` and `bash scripts/prepare-linux-arm64.sh` once. The script prepares the cross-compiler and sysroot under `temp/linux-arm64/`. See the [ARM64 setup and package inspection guide](LINUX_ARM64_BUILD.md).

| Command | Packages in `release/` |
| --- | --- |
| `npm run desktop:build:linux:x64` | x64 DEB and RPM |
| `npm run desktop:build:linux:arm64` | ARM64 DEB and RPM |
| `npm run desktop:build:linux:all` | Both pairs, x64 first |

For a clean dual-architecture build, save any previous packages elsewhere first. The dual build clears `release/` at the start and keeps the x64 pair during the ARM64 build.

```Shell
npm run clean &&
npm install --registry=https://registry.npmmirror.com &&
npm run desktop:build:linux:all
```

Each pair uses one Tauri invocation. If either format fails, the command fails and that pair is not collected. To select individual formats or use the existing installer commands, run one of the following:

```Shell
npm run tauri:build:linux:installers:x64
npm run tauri:build:linux:deb:x64
npm run tauri:build:linux:rpm:x64
```

ARM64 aliases are also available:

```Shell
npm run tauri:build:linux:installers:arm64
npm run tauri:build:linux:deb:arm64
npm run tauri:build:linux:rpm:arm64
```

On a matching Ubuntu/Debian x64 target, install the DEB from the project root.

```Shell
sudo apt install ./release/privacy-watermark-codec-linux-x64.deb
```

To remove the DEB installation later, use the package name from the original file.

```Shell
sudo apt remove "$(dpkg-deb -f ./release/privacy-watermark-codec-linux-x64.deb Package)"
```

On a matching Fedora x64 target, use DNF. Replace `x64` with `arm64` on ARM64. Check runtime dependencies on the target distribution, especially glibc and WebKitGTK. An Ubuntu 26.04 build does not establish compatibility with older distributions.

```Shell
sudo dnf install ./release/privacy-watermark-codec-linux-x64.rpm
```

To remove the RPM installation later, use the package name from the original file.

```Shell
sudo dnf remove "$(rpm -qp --qf '%{NAME}' ./release/privacy-watermark-codec-linux-x64.rpm)"
```

### Linux AppImage, optional

AppImage is kept as an optional single-file Linux distribution format. It is useful when users want to download one executable file and run it without installing a package, but it has higher maintenance cost because it depends on linuxdeploy, AppImage helper downloads, WebKitGTK/GStreamer dependency collection, and local ELF patching tools.

Normal AppImage flow:

```Shell
npm run tauri:build:linux:appimage:diagnose
npm run tauri:build:linux:appimage:prefetch
npm run tauri:build:linux:appimage:x64
```

Run the generated AppImage:

```Shell
chmod u+x ./release/privacy-watermark-codec-linux-x64.AppImage
./release/privacy-watermark-codec-linux-x64.AppImage
```

Verbose AppImage retry for diagnosis only:

```Shell
PWC_APPIMAGE_VERBOSE=1 npm run tauri:build:linux:appimage:x64
```

If GitHub release-asset downloads are slow or blocked, the build script first caches required helper binaries under `target/.tauri/pwc-appimage-tools`, caches raw linuxdeploy helper scripts under `target/.tauri`, and serves release helpers to Tauri through a temporary local mirror. You can also provide a mirror template:

```text
PWC_APPIMAGE_TOOLS_MIRROR_TEMPLATE=https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset> npm run tauri:build:linux:appimage:prefetch
TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE=https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset> npm run tauri:build:linux:appimage:x64
```

During AppImage packaging, Linux FFmpeg binaries are temporarily encoded as `.pwcbin` non-ELF resources so linuxdeploy does not run `patchelf` on the large prebuilt FFmpeg executables. The build script restores the source tree after packaging. At runtime, the Rust backend restores `.pwcbin` resources into the user data cache and verifies them against the manifest hashes before use. AppImage builds set `LDAI_NO_APPSTREAM=1` because appimagetool can treat optional AppStream warnings as fatal; DEB/RPM packages still install the system metainfo file.

### Linux all formats for one architecture

```Shell
npm run tauri:build:linux:x64:all
```

This builds DEB and RPM first, then attempts AppImage. If AppImage fails after DEB/RPM are already produced, the script keeps the successful installer packages in `release/` and reports AppImage as optional.

## Release output

The release script copies distributable artifacts to:

```text
release/
```

Canonical names:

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

Tauri's original bundle output remains under `target/**/release/bundle/`.

## Runtime storage policy

Portable builds and development mode use a writable directory beside the executable when possible:

```text
PrivacyWatermarkCodecData/
├─ webview-data/
└─ work/
```

Linux DEB/RPM packages are normally installed under system locations that ordinary users cannot write to. In that case the app falls back to user data storage, for example:

```text
~/.local/share/privacy-watermark-codec/PrivacyWatermarkCodecData/
├─ webview-data/
└─ work/
```

This fallback prevents installed Linux packages from exiting before the WebView window is created.

## App usage

The three main tabs are **Encode**, **Decode**, and **Unknown image scan**. For FFmpeg information, open **Diagnostics** next to the language switcher in the header.

In all three tabs, selecting files or dropping them onto the media area adds them to the current list. The app skips duplicate paths. Clear the list first to replace its contents.

On macOS, click the red close button or press Command-W to hide the window. Your inputs stay in place and active tasks keep running. Click the Dock icon to bring back the same window.

If you choose **Quit** from the app menu or press Command-Q during a task, select **Continue Processing** to keep working or **Cancel Task and Quit** to stop the task. The app waits for cleanup to finish before quitting. Choosing **Quit** from the Dock icon’s context menu follows macOS behavior and skips the app’s confirmation prompt.

### Encode

1. Open **Encode**.
2. Select images or videos, or drop files or folders onto the media area. The app searches dropped folders and their subfolders for supported media.
3. Click to choose an output directory, or drop the target folder onto the output zone.
4. Enter watermark text.
5. Choose an independent key for each file, a shared batch key, or a custom password. The first two modes always write key files. With a custom password, saving a key file is optional.
6. Start encoding.
7. After at least one file encodes successfully, you can open the output folder from the results. In independent key mode, the app opens the directory you selected. With a shared key or custom password, it opens the subfolder for this batch.
8. Keep the output media, any generated `.key` files, and the evidence manifest.

### Decode

1. Open **Decode**.
2. Select encoded media or drop files or folders onto the media area.
3. Select or drop a `.key` or JSON key file, or enter the original custom password. You can remove imported keys individually.
4. Start decoding and inspection.
5. Review extracted text, tamper status, and suspicious regions. Retry an individual recovery failure with deep recovery. Expand technical details separately.

### Unknown image scan

1. Click to choose unknown images, drop images/folders, or import them from the Windows right-click menu.
2. Start the scan. Use the global **Cancel task** button to stop scanning and keep results for completed images.
3. Review any project watermark headers, privacy metadata, or AI watermark traces. Keyword matches are clues and do not verify the content.

A positive project-header scan means an encrypted project watermark may be present. It does not reveal watermark text without the key or password. A negative scan result is not proof that the image is watermark-free.

## Current validation status

See [macOS 1.0.3 build and launch results](VALIDATION.md#macos-103) for that version’s Mac checks. [VALIDATION.md](VALIDATION.md) records earlier media tests separately. Platform checks apply only to the versions and environments indicated.

| Platform                   | Current status                                 | Notes                                                                                                                                                                       |
| -------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Windows x64 | 2.0.1 NSIS built on Windows 11 x64 | The development build displayed the main window. Static checks confirmed that the packaged app, `ffmpeg`, `ffprobe`, and `ffplay` are x64. The 2.0.1 installer was not run. Installation, encoding, and decoding passed on earlier versions. |
| Windows ARM64 | 2.0.1 NSIS cross-compiled on Windows 11 x64 | Static checks confirmed that the packaged app, `ffmpeg`, `ffprobe`, and `ffplay` are ARM64. Installation and launch on ARM64 hardware remain unverified. |
| macOS ARM64 | 1.0.3 built and launched natively | Built the APP and DMG on macOS 27.2.1. Launched the app from the mounted DMG on Apple silicon and checked the main window. |
| macOS x64 | 1.0.3 built and launched under Rosetta | Built the Intel APP and DMG. Launched the app from the mounted DMG on Apple silicon. Native Intel hardware remains unverified. |
| Linux x64 / amd64 DEB      | Verified                                       | Package installs and launches; runtime data falls back to the user data directory when system install paths are not writable.                                               |
| Linux x64 / amd64 RPM      | Verified through local conversion/install flow | Package launches after install; distribution-native RPM testing is still recommended.                                                                                       |
| Linux x64 / amd64 AppImage | Optional                                       | Previous failures reached appimagetool and failed on optional AppStream validation. The AppImage build now sets`LDAI_NO_APPSTREAM=1`; DEB/RPM still keep system metadata. |
| Linux ARM64 | DEB and RPM cross-builds succeeded | Both packages were built on Ubuntu 26.04 x64. Installation and runtime on ARM64 hardware remain unverified. |

## Security notes

- `.key` files contain derived decryption material. Treat them like password files.
- Custom-password mode depends on the strength and secrecy of the password.
- FFmpeg binaries are checked against the generated manifest before video processing, so replacing bundled FFmpeg files requires regenerating the manifest before release.

## Troubleshooting

### Windows cannot find `link.exe`

If Rust reports ``error: linker `link.exe` not found``, several dependency build scripts may fail together. The project's preflight check runs `cargo --version`, which does not check the linker.

In Visual Studio Installer, check the [MSVC tools for the target architecture and the Windows SDK](#windows-build-prerequisites). Install or repair missing components, then open a new Command Prompt and retry the original command.

### AppImage reports missing tools

```Shell
npm run tauri:build:linux:appimage:diagnose
sudo apt install patchelf binutils file
```

### AppImage fails during AppStream validation

If `pwc-appimage-build.log` contains `Failed to validate AppStream information with appstreamcli`, rebuild with this updated tree. The AppImage build now sets `LDAI_NO_APPSTREAM=1`, the environment variable supported by `linuxdeploy-plugin-appimage`, because AppImage metadata warnings can stop `appimagetool`; DEB/RPM packages still include system metainfo.

### AppImage output is too long

Do not use `PWC_APPIMAGE_VERBOSE=1` for normal builds. Use it only when AppImage fails and you need a detailed `target/**/release/pwc-appimage-build.log`.

### Linux Dock still shows an old icon

Unpin the old icon, run the cleanup command for development entries, and restart the app:

```Shell
npm run linux:desktop:cleanup
```

If a system package was installed, refresh desktop caches or log out and back in.

## Local regression checks

```Shell
cargo test --workspace --offline -- --test-threads=2
npm run test:frontend
npm run test:workflow
npm run build
cargo build --workspace --offline
```

Download dependencies before using offline commands for the first time. Geometry regressions use pinned ciphertext fixtures. Limited test concurrency prevents several wall-clock-bounded recoveries from competing for CPU; image batches in the app are sequential. Production encoding retains OS randomness. Every output must have actual PSNR strictly above 40 dB; this quality gate does not guarantee recovery after every attack.
