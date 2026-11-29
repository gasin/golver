#!/usr/bin/env bash
set -euo pipefail

if (( $# > 1 )); then
    echo 'Usage: build-static-preview.sh [native-snapshot.tsv]' >&2
    exit 2
fi
snapshot=${1:-}
if [[ -n "$snapshot" && "$snapshot" != /* ]]; then snapshot="$PWD/$snapshot"; fi
repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo_root/target}"
output="$repo_root/web/dist-static"

cargo build --locked --release -p tsumego_wasm --target wasm32-unknown-unknown
mkdir -p "$output/wasm" "$output/examples"
wasm-bindgen --target web --no-typescript --out-dir "$output/wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/tsumego_wasm.wasm"
cp web/static-preview/{index.html,spec.html,compare.html,compare.js,preview.js,setup.js,style.css,worker.js} "$output/"
python3 - "$snapshot" <<'PYTHON' | node web/build-static-fixtures.mjs "$output"
from pathlib import Path
import csv
import json
import sys
import tomllib

root = Path("fixtures/sgf")
fixtures = []
for manifest in sorted(root.glob("cases/*/case.toml")):
    case = tomllib.loads(manifest.read_text())
    if not case.get("static_preview", True):
        continue
    if case["expect"]["load"] != "ok" or case["expect"]["validate"] != "ok":
        continue
    source = manifest.with_name("problem.sgf")
    if not source.is_file():
        source = root / case["sgf"]
    rules = manifest.with_name("ko_rules.toml")
    scenarios = tomllib.loads(rules.read_text())["scenarios"] if rules.exists() else {}
    roots = {
        name: {key: v[key] for key in ("to_play", "target", "infinite_pass") if key in v}
        for name, v in scenarios.items()
        if not v.get("after") and not v.get("infinite_after")
    }
    expected = case["expect"].get("preview")
    if expected is None and case["expect"]["life"] in ("Alive", "Dead"):
        expected = {"status": case["expect"]["life"]}
    fixtures.append({"slug": manifest.parent.name, "source": str(source),
                     "scenarios": roots, "expected": expected})

# Show this benchmark on the preview without adding it to the default native suite.
fixtures.append({"slug": "6x6_life", "source": "fixtures/benchmarks/6x6_life.sgf",
                 "scenarios": {}, "expected": {"status": "Alive"}})
native_traces = None
if sys.argv[1]:
    with open(sys.argv[1], encoding="utf-8", newline="") as f:
        native_traces = [r for r in csv.DictReader(f, delimiter="\t", strict=True) if r["mode"] == "trace"]
print(json.dumps({"fixtures": fixtures, "native_traces": native_traces}))
PYTHON
