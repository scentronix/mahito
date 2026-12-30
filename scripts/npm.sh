#!/usr/bin/env bash
# Packs the npm package `mahito` from what scripts/package.sh made for every system, into
# dist/mahito-<version>.tgz.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
files=$(mktemp -d)
trap 'rm -rf "$files"' EXIT
cp npm/ma.js npm/package.json "$files"
mkdir "$files/macos-arm64" "$files/linux-x64" "$files/linux-arm64" "$files/windows-x64"
tar -xzf dist/mahito-macos-arm64.tar.gz -C "$files/macos-arm64"
tar -xzf dist/mahito-linux-x64.tar.gz -C "$files/linux-x64"
tar -xzf dist/mahito-linux-arm64.tar.gz -C "$files/linux-arm64"
unzip -q dist/mahito-windows-x64.zip -d "$files/windows-x64"
# An archive of an earlier build has to stay out: what is on npm cannot be replaced.
for ma in macos-arm64/ma linux-x64/ma linux-arm64/ma windows-x64/ma.exe; do
  grep -aqF "\"version\": \"$version\"" "$files/$ma" || { echo "error: $ma is not $version" >&2; exit 1; }
done
for name in LICENSE README.md SKILL.md THIRD-PARTY-NOTICES; do
  for other in linux-x64 linux-arm64 windows-x64; do
    cmp "$files/macos-arm64/$name" "$files/$other/$name"
    rm "$files/$other/$name"
  done
  mv "$files/macos-arm64/$name" "$files/$name"
done
# npm's page is white, also for who has a dark system.
sed -i.bak '/prefers-color-scheme: dark/d' "$files/README.md" && rm "$files/README.md.bak"
(cd "$files" && npm version --no-git-tag-version "$version" >/dev/null)
npm pack "$files" --pack-destination dist
