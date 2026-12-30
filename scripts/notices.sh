#!/usr/bin/env bash
# Writes the licence files of every library that is in a release, as those libraries ship them.
# `licences` has those of the ones that ship none. This stops at a library without any.
set -euo pipefail
cd "$(dirname "$0")/.."
export LC_ALL=C
cargo fetch --locked --quiet
crates=$(for target in aarch64-apple-darwin x86_64-pc-windows-msvc x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  cargo tree --workspace --locked --edges normal,no-proc-macro --target "$target" --prefix none --format '{p}' || exit 1
done | awk 'NF && !/\(/ {print $1, substr($2, 2)}' | sort -u)

echo "Mahito is under the MIT licence, in the file LICENSE. It has these libraries in it, each under"
echo "a licence of its own."
while read -r name version; do
  files=$(find "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$name-$version" -maxdepth 1 -type f |
    grep -iE '/(licen[cs]e|copying|copyright|notice|unlicense)[^/]*$' |
    grep -v GPL | sort || true) # self_cell offers the GPL too, and is here under its other licence
  if [ -z "$files" ]; then
    files=licences/${name%%_*}
    [ -f "$files" ] || { echo "error: $name $version ships no licence. Put it in $files." >&2; exit 1; }
  fi
  printf '\n%s\n%s %s\n' "--------------------------------------------------------------------------------" "$name" "$version"
  while read -r file; do
    echo
    tr -d '\r' <"$file"
    echo
  done <<<"$files"
done <<<"$crates"

# oxc has code of others in it. This is its THIRD-PARTY-LICENSE, and the licences of three it leaves out.
printf '\n%s\n%s\n\n' "--------------------------------------------------------------------------------" "In the oxc libraries"
cat licences/oxc-third-party

# The ma for Linux has musl in it, so its licence is here. It is in the notices of every system, because
# scripts/npm.sh wants one text for all.
printf '\n%s\n%s\n\n' "--------------------------------------------------------------------------------" "musl"
cat licences/musl
