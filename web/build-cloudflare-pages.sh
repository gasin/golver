#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
build_tools=$(mktemp -d)
trap 'rm -rf -- "$build_tools"' EXIT

export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
if ! command -v rustup >/dev/null; then
    curl -fsSL https://sh.rustup.rs -o "$build_tools/rustup-init.sh"
    sh "$build_tools/rustup-init.sh" -y --no-modify-path --profile minimal --default-toolchain none
fi

# Install the Rust version selected by rust-toolchain.toml and its Wasm target.
rustup toolchain install --no-self-update
rustup target add wasm32-unknown-unknown

# Match the wasm-bindgen version in Cargo.lock and verify the upstream archive.
version=0.2.108
arch=$(uname -m)
case "$arch" in
    x86_64) checksum=d15d7e476feec78d0ec9edc27b8f77279ec7a3e6227756e7036e5cd2066800f4 ;;
    aarch64) checksum=ff323f6a7807cfbab4f635f9df1d81397557cac84063c9cc187878c78408c906 ;;
    *) echo "Unsupported Cloudflare Pages build architecture: $arch" >&2; exit 1 ;;
esac

release="wasm-bindgen-$version-$arch-unknown-linux-musl"
archive="$build_tools/$release.tar.gz"
curl -fsSL "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$version/$release.tar.gz" -o "$archive"
printf '%s  %s\n' "$checksum" "$archive" | sha256sum --check
tar -xzf "$archive" -C "$build_tools" "$release/wasm-bindgen"

PATH="$build_tools/$release:$PATH" bash web/build-static-preview.sh "$@"
