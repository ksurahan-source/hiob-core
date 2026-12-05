#!/bin/sh
set -eu
cd "$(dirname "$0")"
test -z "$(git ls-files '*.py' '*.pyi' '*.pyw' '*.pyc' '*.ipynb')"
cargo test --locked --manifest-path hiob_core/native/Cargo.toml
wheel_dir=$(mktemp -d)
trap 'rm -rf "$wheel_dir"' EXIT
uv sync --frozen --no-install-project
uv build --wheel --out-dir "$wheel_dir"
set -- "$wheel_dir"/*.whl
test "$#" = 1 && test -f "$1"
unzip -Z1 "$1" > "$wheel_dir/files"
if grep -Ei '\.(py|pyw|pyi|pyc)$' "$wheel_dir/files"; then
    exit 1
fi
uv pip install --python .venv/bin/python --no-deps --reinstall "$1"
uv run --frozen --no-sync ./test-native-sdk.sh
