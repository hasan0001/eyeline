#!/bin/bash
# Builds the installer for Windows on a Mac: dist-app/Eyeline-Setup.exe. It needs zig, cargo-zigbuild and makensis, and the
# folder models/ (see packaging/README.md). Usage: scripts/windows.sh
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/plain-paths.sh
TARGET=x86_64-pc-windows-gnu
# Without a language makensis ends with "std::bad_alloc" on a Mac.
export LC_ALL=en_US.UTF-8
VERSION=$(grep -m1 '^version' app/Cargo.toml | cut -d'"' -f2)
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
APP_TARGET="${EYELINE_APP_TARGET:-$PWD/app/target}"
CARGO_TARGET_DIR="$PWD/target/windows-engine" cargo zigbuild --release --target $TARGET --bin eyeline
CARGO_TARGET_DIR="$APP_TARGET" cargo zigbuild --release --target $TARGET --manifest-path app/Cargo.toml -p eye -p eye-mind

F="$PWD/target/new-windows/Eyeline"
rm -rf "$F"
mkdir -p "$F"
cp target/windows-engine/$TARGET/release/eyeline.exe "$APP_TARGET/$TARGET/release/eyeline-eye.exe" \
  "$APP_TARGET/$TARGET/release/eyeline-mind.exe" "$F/"
packaging/gather.sh "$F" windows-x64 $TARGET
python3 -I packaging/icon.py scripts/icon.svg "$F/eyeline.ico"

# Microsoft's C++ runtime, which the ears and the eyes need. Beside the programs it works without an administrator. For a package
# that others get, EYELINE_WITHOUT_RUNTIME=1 leaves it out, see packaging/README.md.
RUNTIME=()
C=models/runtime/windows-x64
if [ -n "${EYELINE_WITHOUT_RUNTIME:-}" ]; then
  echo "without Microsoft's C++ runtime: the installer looks whether the computer has it"
elif [ -e $C/msvcp140.dll ] && [ -e $C/msvcp140_1.dll ] && [ -e $C/vcruntime140.dll ] && [ -e $C/vcruntime140_1.dll ]; then
  cp $C/msvcp140.dll $C/msvcp140_1.dll $C/vcruntime140.dll $C/vcruntime140_1.dll "$F/"
  RUNTIME=(-DHAS_RUNTIME)
else
  echo "Microsoft's C++ runtime is not in $C: on a computer without it, Eyeline cannot listen. See packaging/README.md" >&2
fi

mkdir -p dist-app
makensis -V2 ${RUNTIME[@]+"${RUNTIME[@]}"} -DFOLDER="$F" -DVERSION="$VERSION" -DSIZE="$(du -sk "$F" | cut -f1)" \
  -DOUT="$PWD/dist-app/Eyeline-Setup.exe" packaging/windows/eyeline.nsi
rm -rf target/new-windows
ls -lh dist-app/Eyeline-Setup.exe
