#!/usr/bin/env bash
# Builds what gets installed: the `ma` command line and the script engine, the latter as the
# Python extension module the add-in loads (addin/Mahito/lib).
#
#   scripts/build.sh            both
#   scripts/build.sh engine     only the engine
#
# PYO3_BUILD_EXTENSION_MODULE keeps the engine from linking a Python of its own: inside Fusion
# it must use the interpreter Fusion already runs.
set -euo pipefail
cd "$(dirname "$0")/.."

# A toolchain from Nix links its own libiconv, which exists on no other machine. macOS ships
# the same library, so point the binary at that one and sign it again (a changed binary needs
# a fresh ad-hoc signature to run on Apple silicon).
portable() {
  [ "$(uname -s)" = Darwin ] || return 0
  local linked
  for linked in $(otool -L "$1" | awk '/\/nix\/store\/.*libiconv/ {print $1}'); do
    install_name_tool -change "$linked" /usr/lib/libiconv.2.dylib "$1"
  done
  codesign --force --sign - "$1" 2>/dev/null
  if otool -L "$1" | grep -q "/nix/store"; then
    echo "note: $1 links libraries from the Nix store, so it only runs on this machine" >&2
  fi
}

PYO3_BUILD_EXTENSION_MODULE=1 cargo build --release -p mahito-engine
case "$(uname -s)" in
  Darwin) built=target/release/libmahito_engine.dylib; name=_mahito.abi3.so ;;
  Linux) built=target/release/libmahito_engine.so; name=_mahito.abi3.so ;;
  *) built=target/release/mahito_engine.dll; name=_mahito.pyd ;;
esac
mkdir -p addin/Mahito/lib
cp "$built" "addin/Mahito/lib/$name"
if [ "$(uname -s)" = Darwin ]; then
  install_name_tool -id "@loader_path/$name" "addin/Mahito/lib/$name"
  if otool -L "addin/Mahito/lib/$name" | grep -qi "libpython"; then
    echo "error: the engine links a Python library; it must use Fusion's" >&2
    exit 1
  fi
fi
portable "addin/Mahito/lib/$name"
echo "engine: addin/Mahito/lib/$name"

if [ "${1:-}" != engine ]; then
  cargo build --release -p mahito-cli
  portable target/release/ma
  echo "ma:     target/release/ma"
fi
