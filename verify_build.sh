#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo test --locked --manifest-path hiob_core/native/Cargo.toml
uv sync --frozen --dev
uv run --frozen --dev --no-sync python -m pytest tests -q
uv run --frozen --dev --no-sync ./test-native-sdk.sh
