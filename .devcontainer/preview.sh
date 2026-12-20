#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo_root/target}"

case "${1:-}" in
    build)
        rustup toolchain install
        npm --prefix web/local ci --no-audit --no-fund
        npm --prefix web/local run build
        cargo build --locked -p tsumego_web
        ;;
    start)
        preview_dir="$CARGO_TARGET_DIR/golver-preview"
        preview_binary="$CARGO_TARGET_DIR/debug/tsumego_web"
        if [[ ! -x "$preview_binary" || ! -f web/local/dist/index.html ]]; then
            echo 'The preview build is missing. Rebuild the dev container to restore it.' >&2
            exit 1
        fi
        mkdir -p -- "$preview_dir"
        export TSUMEGO_ALLOW_FIXTURE_WRITE=1
        nohup flock --nonblock --no-fork "$preview_dir/server.lock" "$preview_binary" \
            </dev/null >>"$preview_dir/server.log" 2>&1 &
        for attempt in {1..25}; do
            if curl --fail --silent --max-time 1 http://127.0.0.1:3000/api/expect-options >/dev/null; then
                exit 0
            fi
            sleep 0.2
        done
        echo "The preview did not start. See $preview_dir/server.log." >&2
        exit 1
        ;;
    *)
        echo 'Usage: preview.sh build|start' >&2
        exit 2
        ;;
esac
