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

# Both projects publish versioned Linux archives with the same directory layout.
arch=$(uname -m)
case "$arch" in
    x86_64)
        bindgen_sha=d15d7e476feec78d0ec9edc27b8f77279ec7a3e6227756e7036e5cd2066800f4
        about_sha=3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4 ;;
    aarch64)
        bindgen_sha=ff323f6a7807cfbab4f635f9df1d81397557cac84063c9cc187878c78408c906
        about_sha=eb4d9ff6ebd2518152a8308729431a04b3836e71d2bd5ead7aea69f91a71162e ;;
    *) echo "Unsupported Cloudflare Pages build architecture: $arch" >&2; exit 1 ;;
esac

install_build_tool() {
    local repo=$1 version=$2 checksum=$3 tool=${1##*/}
    local release="$tool-$version-$arch-unknown-linux-musl"
    local archive="$build_tools/$release.tar.gz"
    curl -fsSL "https://github.com/$repo/releases/download/$version/$release.tar.gz" -o "$archive"
    printf '%s  %s\n' "$checksum" "$archive" | sha256sum --check
    tar -xzf "$archive" -C "$build_tools" --strip-components=1 "$release/$tool"
}

# Match wasm-bindgen to Cargo.lock.
install_build_tool wasm-bindgen/wasm-bindgen 0.2.108 "$bindgen_sha"
install_build_tool EmbarkStudios/cargo-about 0.9.3 "$about_sha"
PATH="$build_tools:$PATH" bash web/build-browser.sh "$@"
PATH="$build_tools:$PATH" bash web/build-v1-runtime.sh
