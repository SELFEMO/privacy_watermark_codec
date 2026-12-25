# Building Privacy Watermark Codec on Linux

[English](LINUX_BUILD.md) · [简体中文](LINUX_BUILD.zh-CN.md) · [Project README](README.md)

Use Bash from the project root. The instructions below cover native builds and ARM64 cross-compilation on Ubuntu 26.04 x64. If you already have a package, go to [installation and removal](#installation-and-removal).

## Choose a build

| Goal | Command | Output in `release/` |
| --- | --- | --- |
| Build for this machine | `npm run desktop:build:linux` | One DEB and one RPM |
| Build both architectures on x64 | `npm run desktop:build:linux:all` | Two DEBs and two RPMs |
| Build a portable app for this machine | `npm run tauri:build:linux:appimage` | One AppImage |
| Build all formats for this machine | `npm run tauri:build:linux` | DEB and RPM, then an optional AppImage |

**Save previous packages before building.** The [release script](scripts/build-release.mjs) clears `release/` by default. To add an AppImage to existing installers, use `npm run tauri:build:linux:appimage -- --keep-release`. A new package replaces an older file with the same name.

Run `uname -m` to identify the host. Use the row for the **target** when selecting media tools or inspecting packages.

| Host or target CPU | Filename suffix | Rust target | DEB | RPM | FFmpeg directory |
| --- | --- | --- | --- | --- | --- |
| `x86_64` | `x64` | `x86_64-unknown-linux-gnu` | `amd64` | `x86_64` | `linux_x64` |
| `aarch64` | `arm64` | `aarch64-unknown-linux-gnu` | `arm64` | `aarch64` | `linux_arm64` |

For a first build, [prepare the host](#prepare-the-host) and [restore FFmpeg](#ffmpeg-and-development). For ARM64 installers on x64, also [prepare the ARM64 sysroot](#arm64-cross-compilation). Build an [AppImage](#appimage) on the target architecture because its helpers run target executables.

## Prepare the host

Install the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) and packaging tools. The following commands target Ubuntu 26.04. Omit `nodejs npm` or `rustup` if you already manage those tools separately. Use stable Rust and a Node.js version supported by the project's Vite dependency, such as Node.js 22.12+ in the 22.x series or Node.js 24.

```bash
sudo apt update
sudo apt install git git-lfs nodejs npm rustup build-essential pkg-config curl wget file binutils rpm rpm2cpio cpio \
  libgtk-3-dev libwebkit2gtk-4.1-dev libssl-dev libdbus-1-dev libxdo-dev \
  libayatana-appindicator3-dev librsvg2-dev
```

On a new x64 host, select the stable toolchain and install the native target. On ARM64, use `aarch64-unknown-linux-gnu` instead.

```bash
rustup default stable
rustup target add x86_64-unknown-linux-gnu
npm install
```

Use your regular account for development and packaging. Only system package installation and removal require administrator privileges.

## FFmpeg and development

From a Git checkout, fetch the Linux media tools you need. This example restores both architectures. For a single target, omit the other architecture from both commands. Keep the source archive for packaging.

```bash
git lfs install --local
git lfs pull --include="src-tauri/vendor/ffmpeg/self-built/linux_x64/*,src-tauri/vendor/ffmpeg/self-built/linux_arm64/*,src-tauri/vendor/ffmpeg/source/ffmpeg-corresponding-source-8.1.4.tar.xz" --exclude=""
file src-tauri/vendor/ffmpeg/self-built/linux_{x64,arm64}/{ffmpeg,ffprobe}
```

Expect x86-64 or AArch64 ELF executables. If `file` reports text, resolve the Git LFS pointers first. Release builds package only the project’s own `ffmpeg` and `ffprobe`. The release script checks the target architecture, hashes, build settings and [complete corresponding source](scripts/ffmpeg/README.md) locally without executing the target binaries.

```bash
npm run desktop:dev
```

Open **Diagnostics** and check the tool paths and hashes. Development reads `src-tauri/vendor/ffmpeg/self-built/<platform>/` directly and can use `src-tauri/vendor/ffmpeg/<platform>/` if the self-built directory is absent. The launcher creates temporary desktop entries and icons, then removes them on normal exit. Close the development app before testing an installed package so the single-instance handler does not reopen the development window.

## ARM64 cross-compilation

On Ubuntu 26.04 x64, run these commands once before building ARM64 DEB or RPM packages. Native builds can skip this section.

```bash
rustup target add aarch64-unknown-linux-gnu
bash scripts/prepare-linux-arm64.sh
```

The [preparation script](scripts/prepare-linux-arm64.sh) downloads the cross-compiler from the host's Ubuntu archive and ARM64 dependencies from the Tsinghua mirror of Ubuntu Ports using an isolated APT database and the Ubuntu archive keyring. It extracts packages locally, leaving system sources, foreign architectures and host development libraries unchanged. This workflow requires neither Docker nor QEMU.

Keep `temp/linux-arm64/toolchain/` and `temp/linux-arm64/sysroot/`. The release script scopes the linker and pkg-config paths to ARM64 cross-builds. Project cleanup preserves these directories. To check the target libraries offline, run the following from the project root.

```bash
sysroot="$PWD/temp/linux-arm64/sysroot"
PKG_CONFIG_PATH= PKG_CONFIG_SYSROOT_DIR="$sysroot" \
  PKG_CONFIG_LIBDIR="$sysroot/usr/lib/aarch64-linux-gnu/pkgconfig:$sysroot/usr/share/pkgconfig" \
  pkg-config --print-errors --modversion 'glib-2.0 >= 2.70' 'gio-2.0 >= 2.70' 'gobject-2.0 >= 2.70' 'gdk-3.0 >= 3.22' gtk+-3.0 webkit2gtk-4.1 dbus-1
```

## DEB and RPM

On Linux, `npm run desktop:build` and `npm run desktop:build:linux` build native [DEB](https://v2.tauri.app/distribute/debian/) and [RPM](https://v2.tauri.app/distribute/rpm/) packages. AppImage tooling is optional. Choose one command for a specific output.

| Output | x64 | ARM64 |
| --- | --- | --- |
| DEB and RPM | `npm run desktop:build:linux:x64` | `npm run desktop:build:linux:arm64` |
| DEB only | `npm run tauri:build:linux:deb:x64` | `npm run tauri:build:linux:deb:arm64` |
| RPM only | `npm run tauri:build:linux:rpm:x64` | `npm run tauri:build:linux:rpm:arm64` |

The equivalent installer commands are `npm run tauri:build:linux:installers:x64` and `npm run tauri:build:linux:installers:arm64`. For all four packages, run one command after preparing both targets.

```bash
npm run desktop:build:linux:all
```

The x64 pass runs first. Each pass invokes Tauri once with `--bundles deb,rpm` and the selected target. Both formats must succeed for that pair to be copied. If the ARM64 pass fails, the completed x64 pair stays in `release/`.

```text
release/
├── privacy-watermark-codec-linux-x64.deb
├── privacy-watermark-codec-linux-x64.rpm
├── privacy-watermark-codec-linux-arm64.deb
└── privacy-watermark-codec-linux-arm64.rpm
```

For a clean rebuild, save packages first, run `npm run clean` and reinstall frontend dependencies with `npm install` before building. This also clears Rust and AppImage build caches.

## AppImage

Build on a matching Linux host. Install the additional tools below on Ubuntu. The GStreamer packages provide `gst-inspect-1.0` and the `appsink` plugin.

```bash
sudo apt install patchelf binutils file dpkg-dev gpgv patch ninja-build gstreamer1.0-tools gstreamer1.0-plugins-base
```

The first two commands below are optional. They check local tools and network access, then prefetch the AppImage helpers. The final command builds for x64 and preserves other packages.

```bash
npm run tauri:build:linux:appimage:diagnose
npm run tauri:build:linux:appimage:prefetch
npm run tauri:build:linux:appimage:x64 -- --keep-release
```

On ARM64 use `npm run tauri:build:linux:appimage:arm64 -- --keep-release`. For all formats on **one architecture**, use `npm run tauri:build:linux:x64:all` or `npm run tauri:build:linux:all:arm64` on the corresponding host. If the optional AppImage stage fails, the completed DEB and RPM remain available. A standalone AppImage command reports the failure directly.

### GTK and build caches

The build fetches the GTK and GStreamer plugins at pinned commits, verifies their SHA-256 digests and applies the [linuxdeploy patch](scripts/linuxdeploy.patch) to working copies. On a multiarch host, check that `pkg-config --variable=giomoduledir gio-2.0` selects the native GIO directory. The GTK plugin uses that directory to select `libgiognutls.so` and sets the runtime path to `$APPDIR/usr/lib/gio/modules`.

On Ubuntu hosts with `libgtk-3-0t64` version `3.24.52-0ubuntu1`, the first native AppImage build runs [the GTK preparation script](scripts/prepare-appimage-gtk.sh). It downloads the matching Ubuntu source, [GNOME's keyboard accessibility fix](https://github.com/GNOME/gtk/commit/e6372d2923d04bb2bdc88fa526ca57704ca2664a) and build tools. It checks the source and patch hashes, then compiles a private GTK library with Meson and Ninja. Only the AppImage uses this library. The host GTK installation and accessibility settings stay unchanged.

Before extraction, `dpkg-source` requires a valid `.dsc` signature from [the uploader's public key for this version](scripts/gtk-3.24.52-0ubuntu1.asc). Its fingerprint is `BC27F8FEF77F7207A7BA08BE0D0246F38220EDA6`. Verification is local to this step and leaves the system and user keyrings unchanged.

`prefetch` covers the AppImage helpers. The first GTK build still needs network access, `curl`, a C toolchain and GTK 3 development headers. Later builds reuse the cached library.

| Location | Contents |
| --- | --- |
| `target/.tauri/gtk-3.24.52-e6372d29/<arch>/libgtk-3.so.0` | Patched GTK for `x64` or `arm64` |
| `target/.tauri/pwc-appimage-tools/` | AppImage helpers by architecture and original plugin scripts by digest |
| `target/.tauri/` | Patched linuxdeploy plugin scripts |

`npm run clean` and `npm run clean:rust` remove these caches. The next AppImage build downloads the helpers again and rebuilds GTK on affected hosts. `npm run clean:release` preserves the caches.

## Package inspection

After a dual build, inspect package metadata and files without installing or executing the binaries. For a single architecture or format, keep only the relevant loop entry and commands. The subshell removes its temporary extraction directory on exit.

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

Compare the version to `package.json`, allowing for the RPM release suffix. Check each ELF architecture against the package header. Look for `/usr/bin/privacy-watermark-codec`, `com.privacywatermark.codec.desktop`, hicolor icons, AppStream metadata, `vendor/ffmpeg/manifest.json` and only the matching Linux tool directory. It should contain just `ffmpeg` and `ffprobe`. A listed `ffplay` indicates a packaging error.

## Installation and removal

Choose the matching format and CPU. These examples use x64. Replace `x64` with `arm64` on an ARM64 machine. Keep the installer for the removal commands, which query the package name.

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

**Launching with an empty `PATH`**

The installed DEB and RPM applications add system command directories before GTK starts so the file chooser can find tools such as `bwrap`. The AppImage entry point uses `/bin/bash`. Media processing uses absolute paths from the bundle manifest. These environment changes leave the calling shell's `PATH` intact.

The official AppImage runtime mounts the image before it runs `AppRun`. If the launcher clears `PATH`, point `FUSERMOUNT_PROG` to the system's FUSE helper. Choose one of the following commands. The second runs without a FUSE mount.

```bash
PATH= FUSERMOUNT_PROG=/usr/bin/fusermount3 ./release/privacy-watermark-codec-linux-x64.AppImage
PATH= ./release/privacy-watermark-codec-linux-x64.AppImage --appimage-extract-and-run
```

Launch installed packages from the desktop menu as a regular user. Verify startup on each target distribution, especially on systems with older glibc or WebKitGTK. For removal, close the app and run only the command for the installed format. For an AppImage, remove the downloaded file after quitting.

```bash
sudo apt remove "$(dpkg-deb -f ./release/privacy-watermark-codec-linux-x64.deb Package)"
```

```bash
sudo dnf remove "$(rpm -qp --qf '%{NAME}' ./release/privacy-watermark-codec-linux-x64.rpm)"
```

## Runtime checks

Open **Diagnostics**. For both `ffmpeg` and `ffprobe`, check the version and actual path, then compare the expected and actual SHA-256. For a published build, compare the archive name and SHA-256 under **FFmpeg license and source** with the source attachment on the same GitHub Release.

| Mode | Expected location |
| --- | --- |
| Development | `src-tauri/vendor/ffmpeg/self-built/<platform>/` in the checkout |
| DEB or RPM | `/usr/lib/Privacy Watermark Codec/vendor/ffmpeg/<platform>/` |
| AppImage | `PrivacyWatermarkCodecData/ffmpeg-cache/<platform>/` under the writable data directory |

Here `<platform>` is `linux_x64` or `linux_arm64`. The AppImage build writes encoded `.pwcbin` copies in the build directory so linuxdeploy leaves the original ELF files untouched. On a read-only mount, the app restores the encoded files under `~/.local/share/privacy-watermark-codec/PrivacyWatermarkCodecData/ffmpeg-cache/` by default. A matching SHA-256 allows reuse. Installed builds should resolve their own resources even if the checkout and system FFmpeg are both present.

## Troubleshooting

- **Missing GLib, GTK or WebKitGTK for ARM64** — Repeat the [sysroot check](#arm64-cross-compilation) with the target pkg-config paths. Keep host x64 libraries out of that search path.
- **Missing AppImage tools or plugins** — Run `npm run tauri:build:linux:appimage:diagnose`. If `appsink` is missing, check `gst-inspect-1.0 appsink` on the host and confirm that the package contains `usr/lib/gstreamer-1.0/libgstapp.so`. The AppImage configuration enables `bundleMediaFramework`.
- **Downloads fail** — The build serves cached helpers to Tauri over a temporary local mirror. To use a trusted release mirror, replace the example domain below and keep the placeholders quoted. The templates apply to release helpers, not GTK source downloads.
- **AppStream warnings or verbose output** — Inspect `target/<rust-target>/release/pwc-appimage-build.log`. The build sets `LDAI_NO_APPSTREAM=1` to skip optional validation. DEB and RPM retain their metadata. Use the verbose command below only for diagnosis.
- **Mount denied** — Try the AppImage from a regular desktop session. For a separate extraction-mode check, run `./release/privacy-watermark-codec-linux-x64.AppImage --appimage-extract-and-run`. Its writable temporary directory can change the cache location.
- **Stale Dock icon** — Unpin the old icon, run `npm run linux:desktop:cleanup` or `npm run tauri:dev:cleanup` and relaunch. Both commands remove only project-managed development entries. For installed packages, refresh desktop caches or sign out and back in.

```bash
PWC_APPIMAGE_TOOLS_MIRROR_TEMPLATE='https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset>' npm run tauri:build:linux:appimage:prefetch
TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE='https://mirror.example.com/<owner>/<repo>/releases/download/<version>/<asset>' npm run tauri:build:linux:appimage:x64
PWC_APPIMAGE_VERBOSE=1 npm run tauri:build:linux:appimage:x64
```
