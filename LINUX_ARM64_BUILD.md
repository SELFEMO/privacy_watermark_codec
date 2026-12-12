# Build Linux DEB and RPM packages on Ubuntu 26.04 x64

Use an Ubuntu 26.04 (Resolute) amd64 build host. Build x64 natively and cross-compile ARM64 on the same machine. Neither target needs Docker, QEMU or AppImage tooling for DEB/RPM. The commands below assume Bash and a project checkout. Only host package installation and removal need administrator privileges.

| Output suffix | Rust target | DEB architecture | RPM architecture | Bundled tools |
| --- | --- | --- | --- | --- |
| x64 | `x86_64-unknown-linux-gnu` | `amd64` | `x86_64` | `linux_x64` |
| arm64 | `aarch64-unknown-linux-gnu` | `arm64` | `aarch64` | `linux_arm64` |

## 1. Install the host tools and native development libraries

Install the host tools and native headers. If you already manage Node.js and Rust with version managers, omit the corresponding APT packages. Use Node.js 22.12+ in the Node 22 line and a stable Rust toolchain managed by rustup.

```bash
sudo apt update
sudo apt install git git-lfs nodejs npm rustup build-essential pkg-config curl wget file binutils rpm rpm2cpio cpio \
  libgtk-3-dev libwebkit2gtk-4.1-dev libssl-dev libdbus-1-dev libxdo-dev \
  libayatana-appindicator3-dev librsvg2-dev
rustup default stable
rustup target add x86_64-unknown-linux-gnu
```

## 2. Prepare the ARM64 sysroot on x64

For x64-only builds, skip this section. For a dual build, run these commands from the project root as your regular user.

```bash
rustup target add aarch64-unknown-linux-gnu
bash scripts/prepare-linux-arm64.sh
```

The script downloads the amd64 cross-compiler from the configured Ubuntu host archive. It uses an isolated APT database and the Tsinghua mirror of Ubuntu Ports for Resolute ARM64 packages, with signatures verified by the Ubuntu archive keyring. It extracts packages locally without running package installation scripts, changing system sources or adding a foreign architecture. This keeps the x64 WebKitGTK development package installed.

Keep `temp/linux-arm64/toolchain` and `temp/linux-arm64/sysroot` for subsequent builds. The release script selects the cross-compiler and passes this sysroot to the linker and pkg-config only for ARM64 DEB/RPM cross-builds. The project clean command preserves both directories.

To check the target libraries offline, run the following command from the project root.

```bash
sysroot="$PWD/temp/linux-arm64/sysroot"
PKG_CONFIG_PATH= PKG_CONFIG_SYSROOT_DIR="$sysroot" \
  PKG_CONFIG_LIBDIR="$sysroot/usr/lib/aarch64-linux-gnu/pkgconfig:$sysroot/usr/share/pkgconfig" \
  pkg-config --print-errors --modversion 'glib-2.0 >= 2.70' 'gio-2.0 >= 2.70' 'gobject-2.0 >= 2.70' 'gdk-3.0 >= 3.22' gtk+-3.0 webkit2gtk-4.1 dbus-1
```

## 3. Restore media tools and build

Use a Git checkout with LFS access. From the project root, retrieve the two sets of Linux tools and inspect their ELF headers.

```bash
git lfs install --local
git lfs pull --include="src-tauri/vendor/ffmpeg/linux_x64/*,src-tauri/vendor/ffmpeg/linux_arm64/*" --exclude=""
file src-tauri/vendor/ffmpeg/linux_{x64,arm64}/{ffmpeg,ffprobe,ffplay}
```

Expect x86-64 for x64 and AArch64 for ARM64. Resolve any Git LFS pointers before building. The project requires ffmpeg and ffprobe and packages ffplay when present. The strict manifest step checks target binaries and computes SHA-256 values. During cross-compilation it does not execute ARM64 tools to discover build metadata. The runtime checks the packaged binaries against their recorded hashes.

**Save previous packages outside `release/` first.** For a clean build, run the following sequence. The clean command also removes compilation caches.

```bash
npm run clean &&
npm install --registry=https://registry.npmmirror.com &&
npm run desktop:build:linux:all
```

With dependencies already installed, run just `npm run desktop:build:linux:all`. The first pass clears `release/`. The second pass runs only after the first succeeds and preserves its outputs. Each pass calls Tauri once with `--bundles deb,rpm` and the selected Rust target. A failed or missing format fails that pass. If the ARM64 pass fails, the complete x64 pair remains in `release/`.

```text
release/
├── privacy-watermark-codec-linux-x64.deb
├── privacy-watermark-codec-linux-x64.rpm
├── privacy-watermark-codec-linux-arm64.deb
└── privacy-watermark-codec-linux-arm64.rpm
```

Choose one entry for a smaller build. Each separate invocation starts a new release directory.

| Command | Output |
| --- | --- |
| `npm run desktop:build` or `npm run desktop:build:linux` on Linux | Native DEB and RPM |
| `npm run desktop:build:linux:x64` | x64 DEB and RPM |
| `npm run desktop:build:linux:arm64` | ARM64 DEB and RPM |
| `npm run tauri:build:linux:deb:arm64` | ARM64 DEB only |
| `npm run tauri:build:linux:rpm:arm64` | ARM64 RPM only |

The single-format commands also accept the `:x64` suffix. For an **ARM64 AppImage**, use an ARM64 Linux userspace because its packaging helpers execute target programs. In that environment, use `npm run tauri:build:linux:appimage:arm64` or `npm run tauri:build:linux:all:arm64` for all three formats. Only the AppImage stage is optional in the combined format build. The [Tauri DEB](https://v2.tauri.app/distribute/debian/) and [RPM](https://v2.tauri.app/distribute/rpm/) guides cover platform packaging.

## 4. Inspect the four packages on Linux

These read-only queries show package names, versions, declared architectures, runtime dependencies and installed paths.

```bash
for arch in x64 arm64; do
  base="./release/privacy-watermark-codec-linux-$arch"
  dpkg-deb -f "$base.deb" Package Version Architecture Depends
  dpkg-deb -c "$base.deb"
  rpm -qp --qf '%{NAME} %{VERSION}-%{RELEASE} %{ARCH}\n' "$base.rpm"
  rpm -qpR "$base.rpm"
  rpm -qpl "$base.rpm"
done
```

For this checkout, expect version `1.0.3` plus any packaging revision. Match the architecture table above. Look for `/usr/bin/privacy-watermark-codec`, `com.privacywatermark.codec.desktop`, hicolor icons, AppStream metadata, the FFmpeg manifest and only the matching Linux runtime directory.

To inspect the actual binaries without executing them, unpack each package into a separate temporary directory. Keep the extracted trees outside the project.

```bash
scratch=$(mktemp -d)
for arch in x64 arm64; do
  base="$PWD/release/privacy-watermark-codec-linux-$arch"
  dpkg-deb -x "$base.deb" "$scratch/deb-$arch"
  mkdir "$scratch/rpm-$arch"
  (cd "$scratch/rpm-$arch" && rpm2cpio "$base.rpm" | cpio -id --quiet --no-absolute-filenames)
done
find "$scratch" -type f \( -name privacy-watermark-codec -o -name ffmpeg -o -name ffprobe -o -name ffplay \) -exec file {} +
printf 'Inspection directory: %s\n' "$scratch"
```

Check the ELF architecture of the application and every media tool against the package header. Remove the temporary inspection directory after the review.

## 5. Install and remove on matching machines

Use the package manager on a matching desktop system. Replace `x64` with `arm64` for ARM64. Keep the package file available for the uninstall examples, which query its actual package name.

**Ubuntu/Debian** — install the DEB.

```bash
sudo apt install ./release/privacy-watermark-codec-linux-x64.deb
```

**Fedora** — install the RPM.

```bash
sudo dnf install ./release/privacy-watermark-codec-linux-x64.rpm
```

Launch from the desktop menu as a normal user. Check the application icon and the verification status of ffmpeg and ffprobe in **FFmpeg info**. Ubuntu 26.04 can link against a newer glibc than older distributions provide. Verify startup on each intended target, including a native RPM distribution. Packaging success alone cannot establish runtime compatibility.

When removing the installation, run only the command matching the installed format.

```bash
sudo apt remove "$(dpkg-deb -f ./release/privacy-watermark-codec-linux-x64.deb Package)"
```

```bash
sudo dnf remove "$(rpm -qp --qf '%{NAME}' ./release/privacy-watermark-codec-linux-x64.rpm)"
```
