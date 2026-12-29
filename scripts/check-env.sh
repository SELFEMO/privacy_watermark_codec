#!/usr/bin/env sh
# 检查本机 Node、Rust 和 FFmpeg 工具，报告全部缺失项后以状态码 1 退出。
# Check local Node, Rust and FFmpeg tools. Report all missing commands before exiting with status 1 on failure.
set -eu

cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
if [ -d "$cargo_bin" ]; then
  PATH="$cargo_bin:$PATH"
  export PATH
fi
missing=0

check() {
  if command -v "$1" >/dev/null 2>&1; then
    printf "[OK] %-10s %s\n" "$1" "$(command -v "$1")"
  else
    missing=1
    printf "[MISSING] %s\n" "$1"
  fi
}

check node
check npm
check rustc
check cargo
check ffmpeg
check ffprobe
exit "$missing"
