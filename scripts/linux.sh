#!/bin/bash
# Builds the packages for Linux on a Mac: dist-app/Eyeline-ARCH.deb for Ubuntu, Debian and Mint, and dist-app/Eyeline-ARCH.tar.gz,
# a folder that runs on the others. It needs zig, cargo-zigbuild and the folder models/ (see packaging/README.md).
# Usage: scripts/linux.sh [x86_64] [aarch64]     Without a word it makes both.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/plain-paths.sh
[ $# -gt 0 ] || set -- x86_64 aarch64
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
APP_TARGET="${EYELINE_APP_TARGET:-$PWD/app/target}"
VERSION=$(grep -m1 '^version' app/Cargo.toml | cut -d'"' -f2)
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}"
# The oldest library of C that ONNX Runtime runs with. Ubuntu 20.04, Debian 10 and Fedora 29 have it, and all that came later.
LIBC=2.28

for ARCH in "$@"; do
  case $ARCH in
    x86_64) RUNTIME=linux-x64 ;;
    aarch64) RUNTIME=linux-arm64 ;;
    *) echo "usage: scripts/linux.sh [x86_64] [aarch64]" >&2; exit 2 ;;
  esac
  TARGET=$ARCH-unknown-linux-gnu
  CARGO_TARGET_DIR="$PWD/target/linux-engine" cargo zigbuild --release --target $TARGET.$LIBC --bin eyeline
  sh app/sound/alsa-for-linking.sh "$PWD/target/alsa-$ARCH" $ARCH-linux-gnu
  PKG_CONFIG="$PWD/target/alsa-$ARCH/pkg-config" PKG_CONFIG_ALLOW_CROSS=1 CARGO_TARGET_DIR="$APP_TARGET" \
    cargo zigbuild --release --target $TARGET.$LIBC --manifest-path app/Cargo.toml -p eye -p eye-mind

  F="$PWD/target/new-linux/$ARCH"
  rm -rf "$F"
  mkdir -p "$F"
  cp target/linux-engine/$TARGET/release/eyeline "$APP_TARGET/$TARGET/release/eyeline-eye" \
    "$APP_TARGET/$TARGET/release/eyeline-mind" "$F/"
  packaging/gather.sh "$F" $RUNTIME $TARGET
  python3 -I packaging/linux.py "$F" $ARCH "$VERSION" dist-app
  rm -rf "$F"
done
