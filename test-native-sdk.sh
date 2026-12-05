#!/bin/sh
set -eu
cd "$(dirname "$0")"
: "${VIRTUAL_ENV:?run this check with uv run}"
export PYO3_PYTHON="$VIRTUAL_ENV/bin/python"
base_bin=$(sed -n "s/^home = //p" "$VIRTUAL_ENV/pyvenv.cfg")
export PYTHONHOME="$(dirname "$base_bin")"
for site in "$VIRTUAL_ENV"/lib/python*/site-packages; do
    export PYTHONPATH="$site:$PWD"
done
cargo test --locked --manifest-path hiob_core/native/Cargo.toml --features sdk-check --test sdk -- --test-threads=1
