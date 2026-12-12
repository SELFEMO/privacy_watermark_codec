# Build Linux DEB and RPM packages on Ubuntu 26.04 x64

Use an Ubuntu 26.04 (Resolute) amd64 build host. Build x64 natively and cross-compile ARM64 on the same machine. Neither target needs Docker, QEMU or AppImage tooling for DEB/RPM. The commands below assume Bash and a project checkout. Only the one-time machine setup and package installation/removal need administrator privileges.

| Output suffix | Rust target | DEB architecture | RPM architecture | Bundled tools |
| --- | --- | --- | --- | --- |
| x64 | `x86_64-unknown-linux-gnu` | `amd64` | `x86_64` | `linux_x64` |
| arm64 | `aarch64-unknown-linux-gnu` | `arm64` | `aarch64` | `linux_arm64` |

## 1. Prepare APT once

For x64-only builds, skip ARM64 sources, the foreign architecture and the ARM64 packages below. For a dual build, configure both archives with the **same Ubuntu suites**. The stock amd64 archive does not serve ARM64 binaries.

Open the existing Ubuntu source file with `sudoedit /etc/apt/sources.list.d/ubuntu.sources`. In each amd64 archive and security stanza, add or update this field. Keep the existing URIs, suites, signing key and any other supported architectures you already use, such as i386. Enable at least `main` and `universe`.

```text
Architectures: amd64
```

If the machine has third-party amd64-only sources, restrict those to their supported architectures too. If an ARM64 Ubuntu Ports source already exists, update it instead of adding a duplicate. On a stock installation, create the following new file. Include backports on both sides only if you use them.

```bash
sudo dpkg --add-architecture arm64
sudo tee /etc/apt/sources.list.d/ubuntu-arm64.sources >/dev/null <<'SOURCES'
Types: deb
URIs: https://ports.ubuntu.com/ubuntu-ports
Suites: resolute resolute-updates resolute-security
Components: main restricted universe multiverse
Architectures: arm64
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
SOURCES
sudo apt update
```

If APT requests arm64 from an amd64 mirror or amd64 from Ports, correct the `Architectures` fields before installing packages. When APT reports incompatible versions, compare `apt-cache policy libwebkit2gtk-4.1-dev:amd64 libwebkit2gtk-4.1-dev:arm64` and align the enabled suites. See the [Ubuntu source format](https://manpages.ubuntu.com/manpages/resolute/man5/sources.list.5.html).

## 2. Install the toolchain and development libraries

Install the host tools and native headers. If you already manage Node.js and Rust with version managers, omit the corresponding APT packages. Use Node.js 22.12+ in the Node 22 line and a stable Rust toolchain managed by rustup.

```bash
sudo apt update
sudo apt install git git-lfs nodejs npm rustup build-essential pkg-config curl wget file binutils rpm rpm2cpio cpio \
  libgtk-3-dev libwebkit2gtk-4.1-dev libssl-dev libdbus-1-dev libxdo-dev \
  libayatana-appindicator3-dev librsvg2-dev
rustup default stable
rustup target add x86_64-unknown-linux-gnu
```

For ARM64 cross-compilation, keep the compiler itself on the amd64 host and install the target headers and libraries using the `:arm64` qualifier.

```bash
sudo apt install gcc-aarch64-linux-gnu g++-aarch64-linux-gnu \
  libgtk-3-dev:arm64 libwebkit2gtk-4.1-dev:arm64 libssl-dev:arm64 \
  libdbus-1-dev:arm64 libxdo-dev:arm64 libayatana-appindicator3-dev:arm64 librsvg2-dev:arm64
rustup target add aarch64-unknown-linux-gnu
```

Run the build from a fresh shell if you previously exported cross-compilation variables globally. The existing Cargo configuration selects `aarch64-linux-gnu-gcc`. The release script scopes pkg-config settings to the ARM64 target in the Tauri child process. Ubuntu Multiarch puts the libraries in `/usr/lib/aarch64-linux-gnu` under the host root `/`. The target search path includes that directory's `pkgconfig` subdirectory and `/usr/share/pkgconfig`, with the extra search path cleared. Do not prepend a second sysroot to those installed paths.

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

For this checkout, expect version `1.0.2` plus any packaging revision. Match the architecture table above. Look for `/usr/bin/privacy-watermark-codec`, `com.privacywatermark.codec.desktop`, hicolor icons, AppStream metadata, the FFmpeg manifest and only the matching Linux runtime directory.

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
