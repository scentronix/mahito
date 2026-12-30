#!/usr/bin/env bash
# Runs every check that does not need Fusion: formatting, lints, the Rust tests, and the Python
# suites that drive the engine and the real add-in against the fake Fusion in fake/.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# The Python suites load the engine as cargo test left it in target/debug.
cargo build -p mahito-engine
(cd tests && python3 -m unittest test_engine test_addin)
