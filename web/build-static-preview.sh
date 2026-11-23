#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo_root/target}"
output="$repo_root/web/dist-static"

cargo +1.94.0 build --locked --release -p tsumego_wasm --target wasm32-unknown-unknown
mkdir -p "$output/wasm" "$output/examples"
wasm-bindgen --target web --no-typescript --out-dir "$output/wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/tsumego_wasm.wasm"
cp web/static-preview/{index.html,preview.js,style.css,worker.js} "$output/"
for example in one_move_capture one_move_two_eyes; do
    cp "fixtures/sgf/cases/$example/problem.sgf" "$output/examples/$example.sgf"
done
