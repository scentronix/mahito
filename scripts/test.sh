#!/usr/bin/env bash
# Every check that does not need Fusion: formatting, lints and the tests. Those of mahito-fusion run
# the add-in on a stand-in for Fusion, in the Python that is on this machine.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --all-targets

# What is left only runs, and nothing in it shares files or ports, so it runs side by side.
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
names=(); jobs=()
# The add-in's suite gets copies of its own. Cargo puts what it built in place again for every test
# run, and for a moment there is nothing there.
mkdir "$logs/built"
case "$(uname -s)" in
  Darwin | Linux) cp target/debug/ma target/debug/libmahito_fusion.* "$logs/built" ;;
  *) cp target/debug/ma.exe target/debug/mahito_fusion.dll "$logs/built" ;;
esac
start() { local name=$1; shift; "$@" >"$logs/$name" 2>&1 & names+=("$name"); jobs+=($!); }
run() { cd "$1" && MAHITO_BUILT=$logs/built "$2" -q </dev/null; }
# `cargo test -p` picks other features for what a crate needs than a build of the whole workspace
# does, so it builds nearly everything a second time. This runs what cargo built for all of it.
cargo test -q --workspace --no-run --message-format=json | sed -nE -e 's#\\\\#/#g' \
  -e 's#.*"manifest_path":"([^"]*)/Cargo\.toml".*"profile":\{[^}]*"test":true\}.*"executable":"([^"]*)".*#\1|\2#p' >"$logs/programs"
[ -s "$logs/programs" ] || { echo "cargo named no tests to run" >&2; exit 1; }
while IFS='|' read -r crate program; do
  start "${crate##*/} ${program##*/}" run "$crate" "$program"
done <"$logs/programs"
start doc cargo test -q --workspace --doc
failed=0
for i in "${!names[@]}"; do
  if wait "${jobs[$i]}"; then
    echo "ok      ${names[$i]}"
  else
    failed=1
    echo "FAILED  ${names[$i]}"
    cat "$logs/${names[$i]}"
  fi
done
exit $failed
