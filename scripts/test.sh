#!/usr/bin/env bash
# Every check that does not need Fusion: formatting, lints, the Rust tests, and the add-in's own
# suite, which runs it on the stand-in for Fusion in tests/fake.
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
  Darwin | Linux) cp target/debug/ma target/debug/libmahito_fusion.* "$logs/built"; python=python3 ;;
  *) cp target/debug/ma.exe target/debug/mahito_fusion.dll "$logs/built"; python=python ;;
esac
start() { local name=$1; shift; "$@" >"$logs/$name" 2>&1 & names+=("$name"); jobs+=($!); }
MAHITO_BUILT=$logs/built start add-in "$python" -m unittest discover -s tests
for crate in crates/*/; do
  crate=$(basename "$crate")
  start "$crate" cargo test -q -p "$crate"
done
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
