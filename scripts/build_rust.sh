#!/bin/bash
set -euo pipefail

export PATH="$HOME/.local/share/cargo/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
CRATE_DIR="$ROOT_DIR/rust/thockstar-core"

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: cargo not found in PATH ($PATH)" >&2
    exit 1
fi

mkdir -p "$CRATE_DIR/target/xcode"

if [[ "${CI:-false}" == "true" || "${THOCKSTAR_PORTABLE:-0}" == "1" ]]; then
    echo "Building thockstar-core (release, portable aarch64-apple-darwin)..."
    cargo build --release --target aarch64-apple-darwin --manifest-path "$CRATE_DIR/Cargo.toml"
    cp "$CRATE_DIR/target/aarch64-apple-darwin/release/libthockstar_core.a" "$CRATE_DIR/target/xcode/libthockstar_core.a"
else
    echo "Building thockstar-core (release, local native CPU tuning)..."
    RUSTFLAGS="-C target-cpu=native" cargo build --release --manifest-path "$CRATE_DIR/Cargo.toml"
    cp "$CRATE_DIR/target/release/libthockstar_core.a" "$CRATE_DIR/target/xcode/libthockstar_core.a"
fi

echo "Built $CRATE_DIR/target/xcode/libthockstar_core.a"
