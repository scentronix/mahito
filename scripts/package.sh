#!/usr/bin/env bash
# Packs what scripts/build.sh built for this system into dist/, as scripts/install.sh and
# scripts/install.ps1 take it. Unpacked by hand it works too: `ma install` looks beside itself.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p dist
files=$(mktemp -d)
trap 'rm -rf "$files"' EXIT
cp LICENSE README.md "$files"
scripts/notices.sh >"$files/THIRD-PARTY-NOTICES"
case "$(uname -s) $(uname -m)" in
  "Darwin arm64")
    cp target/release/ma addin/Mahito/lib/_mahito.abi3.so "$files"
    # Attributes of this Mac's files are not part of a release.
    COPYFILE_DISABLE=1 tar --no-xattrs -czf dist/mahito-macos-arm64.tar.gz -C "$files" .
    ;;
  MINGW* | MSYS*)
    cp target/release/ma.exe addin/Mahito/lib/_mahito.pyd "$files"
    rm -f dist/mahito-windows-x64.zip
    (cd "$files" && 7z a -bso0 "$OLDPWD/dist/mahito-windows-x64.zip" .)
    ;;
  *) echo "error: there are no releases for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac
ls -l dist
