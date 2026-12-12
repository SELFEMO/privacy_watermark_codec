#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
root="$PWD/temp/linux-arm64"
mkdir -p "$root"/{toolchain,sysroot,apt/{lists/partial,archives/partial,compiler,empty}}
cd "$root/apt"

# Use a separate package database so APT never replaces the host's desktop libraries.
touch status
printf 'deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] https://mirrors.tuna.tsinghua.edu.cn/ubuntu-ports/ %s main\n' \
  resolute resolute-updates resolute-security > arm64.list
cat > apt.conf <<EOF
Dir::Etc::parts "$PWD/empty";
Dir::Etc::main "/dev/null";
Dir::Etc::sourcelist "$PWD/arm64.list";
Dir::Etc::sourceparts "$PWD/empty";
Dir::State::lists "$PWD/lists/";
Dir::State::status "$PWD/status";
Dir::Cache "$PWD/";
Dir::Cache::archives "$PWD/archives/";
APT::Architecture "arm64";
APT::Architectures { "arm64"; };
Acquire::Languages "none";
EOF

APT_CONFIG="$PWD/apt.conf" apt-get update --error-on=any
APT_CONFIG="$PWD/apt.conf" apt-get install --download-only --no-install-recommends -y \
  libc6-dev libwebkit2gtk-4.1-dev libdbus-1-dev

cd compiler
apt-get download gcc-aarch64-linux-gnu gcc-15-aarch64-linux-gnu cpp-15-aarch64-linux-gnu \
  binutils-aarch64-linux-gnu libgcc-15-dev-arm64-cross
for package in *.deb; do
  dpkg-deb -x "$package" "$root/toolchain"
done
for package in ../archives/*.deb; do
  dpkg-deb -x "$package" "$root/sysroot"
done
ln -sfn usr/lib "$root/sysroot/lib"
