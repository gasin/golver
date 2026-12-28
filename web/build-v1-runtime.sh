#!/usr/bin/env bash
# Keep already-open v1 tabs working during the first v2 rollout. Never
# publish v1 HTML over the current routes. Retire this step after cutover.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
revision=bdf74b453cf7526aed18c0db9b4ed0526bbb5fbc # v1-web
output="$PWD/web/dist-static"
test -f "$output/v2/worker.js"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
# CI and Pages may have a shallow checkout. Fetch only the pinned tree.
source_repo=$PWD
if ! git cat-file -e "$revision^{commit}" 2>/dev/null; then
    source_repo="$scratch/source.git"
    git init --quiet --bare "$source_repo"
    git -C "$source_repo" fetch --no-tags --depth=1 https://github.com/gasin/golver.git "$revision"
fi
git -C "$source_repo" archive "$revision" | tar -x -C "$scratch"
(
    cd "$scratch"
    unset CARGO_TARGET_DIR
    bash web/build-browser.sh
)
legacy="$scratch/web/dist-static"
cp -R "$legacy"/{wasm,examples,*.js} "$output/"
cp "$legacy"/practice/*.js "$output/practice/"
cp "$legacy/third-party-licenses.html" "$output/v1-third-party-licenses.html"
node web/check-cutover.mjs "$legacy"
