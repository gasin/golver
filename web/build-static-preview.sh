#!/usr/bin/env bash
set -euo pipefail
if (( $# > 1 )); then
    echo 'Usage: build-static-preview.sh [native-tsumego-cli]' >&2
    exit 2
fi
native=${1:-}
if [[ -n "$native" && "$native" != /* ]]; then native="$PWD/$native"; fi
repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo_root/target}"
# Keep the 34 MiB initial size in sync with the Worker. Include room for static data above the 32 MiB stack.
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="${CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS:-} -C link-arg=-z -C link-arg=stack-size=33554432 -C link-arg=--initial-memory=35651584 -C link-arg=--import-memory"
output="$repo_root/web/dist-static"

cargo build --locked --release -p tsumego_wasm --target wasm32-unknown-unknown
mkdir -p "$output/wasm" "$output/examples"
wasm-bindgen --target web --no-typescript --out-dir "$output/wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/tsumego_wasm.wasm"
cp web/static-preview/{index.html,help.html,references.html,preview.js,initial-values.js,setup.js,style.css,worker.js} "$output/"
cp LICENSE "$output/wasm/LICENSE"
node web/build-static-license.mjs "$output"
node web/build-static-fixtures.mjs "$output" "$native"
