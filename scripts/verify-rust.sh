#!/bin/bash
# Rust layout tests, with cargo state and scratch files under ZEO_ROOT.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
source scripts/zeo-root.sh
TMPDIR=$(zeo_dir tmp)
CARGO_HOME=$(zeo_dir cache/cargo)
CARGO_TARGET_DIR=$(zeo_dir cache/cargo-target)
export TMPDIR CARGO_HOME CARGO_TARGET_DIR
cargo --version
cargo test --manifest-path rust/Cargo.toml --locked --offline
