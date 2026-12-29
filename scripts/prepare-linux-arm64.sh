#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
root="$PWD/temp/linux-arm64"
codename=${UBUNTU_CODENAME:-$(. /etc/os-release && printf '%s' "$VERSION_CODENAME")}
gcc_major=${GCC_MAJOR:-15}
rm -rf "$root"/{toolchain,sysroot,apt/compiler,apt/archives}
mkdir -p "$root"/{toolchain,sysroot,apt/{lists/partial,archives/partial,compiler,empty}}
cd "$root/apt"

# apt.conf 隔离软件包数据库，仅下载 ARM64 头文件和库及其依赖，避免替换宿主桌面库。
# Isolate the package database with apt.conf and download ARM64 headers, libraries and dependencies without replacing host desktop libraries.
touch status
printf 'deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] https://mirrors.tuna.tsinghua.edu.cn/ubuntu-ports/ %s main\n' \
  "$codename" "$codename-updates" "$codename-security" > arm64.list
apt_path=${PWD//\\/\\\\}
apt_path=${apt_path//\"/\\\"}
cat > apt.conf <<EOF
Dir::Etc::parts "$apt_path/empty";
Dir::Etc::main "/dev/null";
Dir::Etc::sourcelist "$apt_path/arm64.list";
Dir::Etc::sourceparts "$apt_path/empty";
Dir::State::lists "$apt_path/lists/";
Dir::State::status "$apt_path/status";
Dir::Cache "$apt_path/";
Dir::Cache::archives "$apt_path/archives/";
APT::Architecture "arm64";
APT::Architectures { "arm64"; };
Acquire::Languages "none";
EOF

APT_CONFIG="$PWD/apt.conf" apt-get update --error-on=any
APT_CONFIG="$PWD/apt.conf" apt-get install --download-only --no-install-recommends -y \
  libc6-dev libwebkit2gtk-4.1-dev libdbus-1-dev

# 交叉工具链与目标库分开解包，按 usrmerge 将 sysroot/lib 链到 usr/lib，供交叉链接器定位动态加载器和基础库。
# Unpack cross tools separately from target libraries. Mirror usrmerge with sysroot/lib pointing to usr/lib so the cross-linker can locate the loader and base libraries.
cd compiler
apt-get download gcc-aarch64-linux-gnu "gcc-$gcc_major-aarch64-linux-gnu" "cpp-$gcc_major-aarch64-linux-gnu" \
  binutils-aarch64-linux-gnu "libgcc-$gcc_major-dev-arm64-cross"
for package in *.deb; do
  dpkg-deb -x "$package" "$root/toolchain"
done
ln -sfn "aarch64-linux-gnu-gcc-$gcc_major" "$root/toolchain/usr/bin/aarch64-linux-gnu-gcc"
for package in ../archives/*.deb; do
  dpkg-deb -x "$package" "$root/sysroot"
done
ln -sfn usr/lib "$root/sysroot/lib"
