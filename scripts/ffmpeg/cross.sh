#!/usr/bin/env bash
set -eo pipefail

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    [[ $1 == fetch ]] || { echo "Usage: bash scripts/ffmpeg/cross.sh fetch" >&2; exit 2; }
    cd "$(dirname "$0")/../.."
    mkdir -p temp/ffmpeg/tools/cross
    cd temp/ffmpeg/tools/cross
    fetch_tool() {
        curl -fsSL --retry 2 "$2" -o "$1.tar.xz"
        echo "$3  $1.tar.xz" | shasum -a 256 -c -
        mkdir -p "$1"
        tar -xf "$1.tar.xz" --strip-components=1 -C "$1"
    }
    fetch_tool llvm-mingw \
        https://github.com/mstorsjo/llvm-mingw/releases/download/20250613/llvm-mingw-20250613-ucrt-macos-universal.tar.xz \
        25f93d2ab2d75903a282cf2ec620caa175afbfc19f705767224d124892fecc76
    fetch_tool zig \
        https://ziglang.org/download/0.14.1/zig-aarch64-macos-0.14.1.tar.xz \
        39f3dc5e79c22088ce878edc821dedb4ca5a1cd9f5ef915e9b3cc3053e8faefa
    exit
fi

export PATH="$TOOLS/cross/llvm-mingw/bin:$PATH"
export AR=llvm-ar RANLIB=llvm-ranlib STRIP=llvm-strip NM=llvm-nm STRINGS=llvm-strings
COMMON_CFLAGS=
COMMON_LDFLAGS=-static
case "$PLATFORM" in
    windows_*)
        HOST="$ARCH-w64-mingw32"
        TARGET_OS=mingw32
        MESON_SYSTEM=windows
        export CC="$HOST-clang" CXX="$HOST-clang++" RC="$HOST-windres"
        FFMPEG_EXTRA=(--cross-prefix="$HOST-" --disable-pthreads)
        ;;
    linux_*)
        HOST="$ARCH-linux-musl"
        TARGET_OS=linux
        MESON_SYSTEM=linux
        export ZIG_GLOBAL_CACHE_DIR="$BUILD/zig-cache"
        export PATH="$BUILD/bin:$PATH"
        mkdir -p "$BUILD/bin"
        for compiler in cc c++; do
            cat > "$BUILD/bin/$HOST-$compiler" <<EOF
#!/bin/sh
if [ "\$#" = 1 ] && [ "\$1" = -v ]; then set -- --version; fi
exec "$TOOLS/cross/zig/zig" $compiler -target $HOST -mcpu=baseline -fno-sanitize=undefined "\$@"
EOF
            chmod +x "$BUILD/bin/$HOST-$compiler"
        done
        export CC="$HOST-cc" CXX="$HOST-c++"
        ;;
esac
