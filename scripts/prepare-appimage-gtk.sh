#!/usr/bin/env bash
# 用 e6372d29 修复 Ubuntu GTK 3.24.52-0ubuntu1 的无障碍崩溃，重建前核对源码和补丁的 SHA-256 及 .dsc 的 GPG 签名。
# Rebuild Ubuntu GTK 3.24.52-0ubuntu1 with e6372d29 for the accessibility crash. Check source and patch SHA-256 values and the GPG signature on the .dsc first.
set -euo pipefail

output="$(realpath -m "$1")"
signer="$(realpath "$(dirname "$0")/gtk-3.24.52-0ubuntu1.asc")"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"

archive=https://mirrors.tuna.tsinghua.edu.cn/ubuntu/pool/main/g/gtk+3.0
for file in gtk+3.0_3.24.52.orig.tar.xz gtk+3.0_3.24.52-0ubuntu1.{debian.tar.xz,dsc}; do
  curl --proto '=https' --proto-redir '=https' -fsSLO "$archive/$file"
done
curl --proto '=https' --proto-redir '=https' -fsSL https://github.com/GNOME/gtk/commit/e6372d2923d04bb2bdc88fa526ca57704ca2664a.diff -o gtk-a11y.diff
sha256sum -c <<'SHA256'
80931fa472a77b9a164f6740e3c0b444fac6770054632d35a7ff9d679e5e7b9f  gtk+3.0_3.24.52.orig.tar.xz
f8ad3b251e5b17c2579f5ea5eda842c8f18e258a09dc2974c6f459d4eafd3d39  gtk+3.0_3.24.52-0ubuntu1.debian.tar.xz
e728d7ed6115281cf76129a96f92e309d69eeafb696a88cf3a9884a0b1fa3dc1  gtk+3.0_3.24.52-0ubuntu1.dsc
0ec34844a4497965a75d911f1877df93f8254d77b3c4cdbacddd4015b556c14d  gtk-a11y.diff
SHA256
dpkg-source --require-valid-signature --no-vendor-certs --signer-certs="$signer" -x gtk+3.0_3.24.52-0ubuntu1.dsc gtk
patch -d gtk -p1 --fuzz=0 < gtk-a11y.diff

# 把 Meson、sassc 等解包到临时目录，用 Meson 和 Ninja 构建 libgtk-3.so.0，交付前移除构建环境的 RPATH。
# Unpack Meson, sassc and dependencies into temporary storage. Build libgtk-3.so.0 with Meson and Ninja and strip the build RPATH before packaging.
apt-get download meson sassc libsass1 libxml2-utils
for package in *.deb; do dpkg-deb -x "$package" tools; done
export PATH="$work/tools/usr/bin:/usr/bin:/bin"
export PYTHONPATH="$work/tools/usr/lib/python3/dist-packages"
export LD_LIBRARY_PATH="$work/tools/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
cd gtk
export CFLAGS="$(dpkg-buildflags --get CFLAGS)"
export CPPFLAGS="$(dpkg-buildflags --get CPPFLAGS)"
export LDFLAGS="$(dpkg-buildflags --get LDFLAGS)"
meson setup build --prefix=/usr --buildtype=plain -Dbroadway_backend=true -Dprofiler=true \
  -Dintrospection=false -Dtests=false -Ddemos=false -Dexamples=false
ninja -C build -j 6 gtk/libgtk-3.so.0.2420.32
lib=build/gtk/libgtk-3.so.0.2420.32
strip --strip-unneeded "$lib"
patchelf --remove-rpath "$lib"
install -Dm755 "$lib" "$output"
