#!/usr/bin/env bash
set -euo pipefail
if (( $# > 1 )); then
    echo 'Usage: build-browser.sh [--wasm-only | native-tsumego-cli]' >&2
    exit 2
fi
native=${1:-}
if [[ -n "$native" && "$native" != --wasm-only && "$native" != /* ]]; then native="$PWD/$native"; fi
repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo_root/target}"
# Keep the 34 MiB initial size in sync with the Worker. Include room for static data above the 32 MiB stack.
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="${CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS:-} -C link-arg=-z -C link-arg=stack-size=33554432 -C link-arg=--initial-memory=35651584 -C link-arg=--import-memory"
output="$repo_root/web/dist-static"

# Keep Cargo's usual release split for Wasm. A single codegen unit helps
# native search but slows down initial move evaluation on V8.
cargo build --locked --release -p tsumego_wasm --target wasm32-unknown-unknown \
    --config profile.release.package.tsumego_core.codegen-units=16
runtime="$output/v3"
# Rebuild the generated site from scratch so retired assets cannot be redeployed.
if [[ "$native" != --wasm-only ]]; then rm -rf -- "$output"; fi
mkdir -p "$runtime/wasm" "$runtime/examples"
wasm-bindgen --target web --no-typescript --out-dir "$runtime/wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/tsumego_wasm.wasm"
if [[ "$native" == --wasm-only ]]; then exit 0; fi
cp web/browser/{references.html,style.css} "$output/"
cp web/browser/{preview.js,solver-session.js,i18n.js,solver-messages.js,icons.js,mobile.js,analysis-ui.js,ko-display.js,move-evaluation.js,initial-values.js,split-search.js,problem.js,transfer.js,setup.js,worker.js} "$runtime/"
cp LICENSE "$runtime/wasm/LICENSE"
cargo about generate --locked --fail --manifest-path crates/tsumego_wasm/Cargo.toml \
    --target wasm32-unknown-unknown --config web/about.toml \
    --output-file "$output/third-party-licenses.html" web/about.hbs
node web/build-static-license.mjs "$output"
node web/build-static-fixtures.mjs "$runtime" "$native"
node web/practice/build.mjs --site "$output"
if [[ -n "$native" ]]; then
    node web/practice/check-lines.mjs
fi
