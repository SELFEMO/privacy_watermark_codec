#!/usr/bin/env bash
set -eo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
PLATFORM=$1
case "$PLATFORM" in
    macos_arm64|linux_arm64|windows_arm64) ARCH=aarch64 ;;
    macos_x64|linux_x64|windows_x64) ARCH=x86_64 ;;
    *) echo "Usage: bash scripts/ffmpeg/build.sh {macos,linux,windows}_{arm64,x64}" >&2; exit 2 ;;
esac

SOURCES="$ROOT/temp/ffmpeg/sources"
TOOLS="$ROOT/temp/ffmpeg/tools"
BUILD="$ROOT/temp/ffmpeg/build/$PLATFORM"
PREFIX="$BUILD/prefix"
OUT="$ROOT/temp/ffmpeg/out/$PLATFORM"
JOBS=${JOBS:-4}
unset CFLAGS CXXFLAGS CPPFLAGS LDFLAGS CPATH LIBRARY_PATH
export PATH="$TOOLS/venv/bin:$TOOLS/bin:$PATH"
export PKG_CONFIG_LIBDIR="$PREFIX/lib/pkgconfig" PKG_CONFIG_PATH=
export GIT_CEILING_DIRECTORIES="$BUILD" LC_ALL=C
node "$ROOT/scripts/ffmpeg/sources.mjs" check-inputs
rm -rf "$BUILD/src" "$BUILD/dav1d" "$PREFIX"
mkdir -p "$BUILD/src" "$PREFIX/include" "$PREFIX/lib" "$OUT"

EXE=
FFMPEG_EXTRA=()
X264_EXTRA=()
case "$PLATFORM" in
    macos_*)
        if [[ $ARCH == aarch64 ]]; then
            APPLE_ARCH=arm64
            export MACOSX_DEPLOYMENT_TARGET=11.0
        else
            APPLE_ARCH=x86_64
            export MACOSX_DEPLOYMENT_TARGET=10.13
        fi
        HOST="$ARCH-apple-darwin"
        TARGET_OS=darwin
        MESON_SYSTEM=darwin
        export CC=clang CXX=clang++ AR=ar RANLIB=ranlib STRIP=strip NM=nm
        COMMON_CFLAGS="-arch $APPLE_ARCH -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET"
        COMMON_LDFLAGS="$COMMON_CFLAGS -Wl,-dead_strip_dylibs"
        ;;
    *)
        source "$ROOT/scripts/ffmpeg/cross.sh"
        if [[ $TARGET_OS == mingw32 ]]; then EXE=.exe; fi
        ;;
esac

for lib in zlib dav1d x264 ffmpeg; do
    mkdir -p "$BUILD/src/$lib"
    tar -xf "$SOURCES/$lib".tar.* --strip-components=1 -C "$BUILD/src/$lib"
done

echo "[$PLATFORM] zlib"
(
    cd "$BUILD/src/zlib"
    if [[ $TARGET_OS == mingw32 ]]; then
        make -j"$JOBS" -f win32/Makefile.gcc CC="$CC" AR="$AR" LOC="$COMMON_CFLAGS" libz.a
    else
        CFLAGS="-O3 $COMMON_CFLAGS" LDFLAGS="$COMMON_LDFLAGS" \
            ./configure --static --prefix="$PREFIX" --uname="$TARGET_OS"
        make -j"$JOBS" libz.a
    fi
    install -m 644 zconf.h zlib.h "$PREFIX/include/"
    install -m 644 libz.a "$PREFIX/lib/"
) > "$BUILD/zlib.log" 2>&1

echo "[$PLATFORM] dav1d"
cat > "$BUILD/cross.ini" <<EOF
[binaries]
c = '$CC'
ar = '$AR'
strip = '$STRIP'
pkg-config = 'pkg-config'
[host_machine]
system = '$MESON_SYSTEM'
cpu_family = '$ARCH'
cpu = '$ARCH'
endian = 'little'
[properties]
needs_exe_wrapper = true
EOF
(
    CFLAGS="$COMMON_CFLAGS" LDFLAGS="$COMMON_LDFLAGS" \
        meson setup "$BUILD/dav1d" "$BUILD/src/dav1d" --cross-file "$BUILD/cross.ini" \
        --prefix "$PREFIX" --libdir lib --default-library static --buildtype release \
        --wrap-mode nodownload -Denable_tests=false -Denable_tools=false
    ninja -C "$BUILD/dav1d" -j"$JOBS" install
) > "$BUILD/dav1d.log" 2>&1

echo "[$PLATFORM] x264"
(
    cd "$BUILD/src/x264"
    CFLAGS="$COMMON_CFLAGS" LDFLAGS="$COMMON_LDFLAGS" \
        ./configure --host="$HOST" --prefix="$PREFIX" --enable-static --enable-pic \
        --bit-depth=8 --chroma-format=all --disable-cli --disable-opencl "${X264_EXTRA[@]}"
    make -j"$JOBS" install-lib-static
) > "$BUILD/x264.log" 2>&1

echo "[$PLATFORM] ffmpeg + ffprobe"
cd "$BUILD/src/ffmpeg"
(
    ./configure --enable-cross-compile --host-cc=/usr/bin/cc --target-os="$TARGET_OS" --arch="$ARCH" \
        --cc="$CC" --cxx="$CXX" --ld="${LD:-$CC}" --ar="$AR" --nm="$NM" \
        --ranlib="$RANLIB" --strip="$STRIP" --pkg-config=pkg-config --pkg-config-flags=--static \
        --extra-cflags="$COMMON_CFLAGS -I../../prefix/include" \
        --extra-ldflags="$COMMON_LDFLAGS -L../../prefix/lib" \
        --enable-static --disable-shared --disable-autodetect --disable-network \
        --disable-ffplay --disable-sdl2 --disable-doc --disable-debug \
        --enable-gpl --enable-version3 --enable-libx264 --enable-libdav1d --enable-zlib \
        "${FFMPEG_EXTRA[@]}"
    make -j"$JOBS" "ffmpeg$EXE" "ffprobe$EXE"
) > "$BUILD/ffmpeg.log" 2>&1

install -m 755 "ffmpeg$EXE" "ffprobe$EXE" "$OUT/"
{
    echo "Target: $PLATFORM ($HOST)"
    "$CC" --version
    if [[ $TARGET_OS == darwin ]]; then echo "macOS SDK: $(xcrun --show-sdk-version)"; fi
    if [[ $ARCH == x86_64 ]]; then nasm -v; fi
    echo "meson $(meson --version), ninja $(ninja --version), pkg-config $(pkg-config --version)"
    echo "dav1d $(pkg-config --modversion dav1d), x264 $(pkg-config --modversion x264)"
    grep '^#define ZLIB_VERSION ' "$PREFIX/include/zlib.h"
    grep '^#define FFMPEG_CONFIGURATION ' config.h
} > "$OUT/build-info.txt"
echo "[$PLATFORM] $OUT"
