#!/bin/bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
export TMPDIR="$ROOT/.build/tmp"
export CARGO_TARGET_DIR="$ROOT/.build/rust"
export CARGO_HOME="${CARGO_HOME:-$ROOT/.build/cargo}"
mkdir -p "$TMPDIR" "$CARGO_TARGET_DIR" "$CARGO_HOME" .build/qa
cargo test --locked --manifest-path desktop/src-tauri/Cargo.toml --test workflows "$@" -- --nocapture
