#!/usr/bin/env bash
# Builds what `ma install` installs: the `ma` command line, and the native module that Mahito's
# add-in loads inside Fusion (addin/Mahito/lib).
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

# PYO3_BUILD_EXTENSION_MODULE keeps the module from linking a Python of its own: inside Fusion
# it has to use the one that Fusion runs. With PYO3_NO_PYTHON it takes none to build either.
PYO3_BUILD_EXTENSION_MODULE=1 PYO3_NO_PYTHON=1 cargo build --release -p mahito-fusion
case "$(uname -s)" in
  Darwin) built=target/release/libmahito_fusion.dylib; name=_mahito.abi3.so ;;
  Linux) built=target/release/libmahito_fusion.so; name=_mahito.abi3.so ;;
  *) built=target/release/mahito_fusion.dll; name=_mahito.pyd ;;
esac
mkdir -p addin/Mahito/lib
cp "$built" "addin/Mahito/lib/$name"
if [ "$(uname -s)" = Darwin ]; then
  install_name_tool -id "@loader_path/$name" "addin/Mahito/lib/$name"
  if otool -L "addin/Mahito/lib/$name" | grep -qi "libpython"; then
    echo "error: the module links a Python library; it must use Fusion's" >&2
    exit 1
  fi
fi
portable "addin/Mahito/lib/$name"
echo "add-in: addin/Mahito/lib/$name"

# On Linux, MAHITO_STATIC=1 links ma with musl, so that it runs on every distribution, as the releases
# do. Otherwise it may not run where glibc is older than here. This needs the target for musl first:
# `rustup target add $(uname -m)-unknown-linux-musl`.
if [ -n "${MAHITO_STATIC:-}" ]; then
  static=$(uname -m)-unknown-linux-musl
  cargo build --release -p mahito-cli --target "$static"
  cp "target/$static/release/ma" target/release/ma
else
  cargo build --release -p mahito-cli
fi
portable target/release/ma
echo "ma:     target/release/ma"
