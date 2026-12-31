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
for crate in crates/*/; do
  crate=$(basename "$crate")
  MAHITO_BUILT=$logs/built start "$crate" cargo test -q --no-fail-fast -p "$crate"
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
