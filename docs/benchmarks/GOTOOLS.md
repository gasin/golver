# Local GoTools benchmarks

The [public suite](README.md) needs only the checkout. GoTools measurements require a separately obtained database and an explicit private suite manifest. Keep source files, SGFs, manifests, snapshots and experimental weights outside Git. Publish aggregate measurements only.

## Prepare the data

Read the [terms and selection rules](../../fixtures/benchmarks/README.md#gotools). Use Python 3.11 or later on a POSIX filesystem. Set `GOTOOLS_DATA_DIR` to an owner-only directory outside Git and place `ld40000.zip` there. Run from the repository root.

```sh
python3 -m scripts.benchmarks.gotools.prepare --min-target-stones 5
```

Reuse an existing `prepared/` if its `source.json` records `min_target_stones` as `5` and `selection` as `largest-enclosed-chain-v3`. Preparation creates the position database. Keep the frozen suite selections separately.

## First-move comparisons

Follow the [single-process benchmark rule](README.md#run-benchmarks-in-isolation) during timed selection and comparison. Run each case and each build separately.

| Suite | Frozen selection |
| --- | --- |
| `speed-v2` | 20 problems per baseline time band, ten per starting role. The bands are 10–100 ms, 100 ms–1 s and 1–10 s, excluding the upper endpoint. |
| `aux-v2` | 30 with the most auxiliary evaluations (`count`), then 30 with the highest auxiliary share among problems with at least 10,000 evaluations (`share`). Exclude source problems already chosen for either group or for `speed-v2`. |

The auxiliary selection used problems completed by both DFS and DFPN, ranked by DFPN counters. Keep the original membership across builds. The optional `speed-v2-hard` and `speed-v2-unresolved` groups track runs of at least 10 seconds and incomplete runs respectively.

Each private JSON manifest has `format` 1, a `suite` name prefixed by `golver-private-gotools/`, a `cases` map from case ID to SGF SHA-256 and a `tiers` map from the same IDs to group names. For a custom selection use a distinct suite name and omit `tiers`. The runner verifies both the prepared manifest and the selected SGF bytes.

```sh
cargo build --release --locked -p tsumego_cli
suite=speed-v2  # or aux-v2
dir="$GOTOOLS_DATA_DIR/benchmarks/speed-v2"
mkdir -p "$GOTOOLS_DATA_DIR/runs"
out="$GOTOOLS_DATA_DIR/runs/gotools-$suite-$(date +%Y%m%d-%H%M%S).json"
python3 -m scripts.benchmarks.spec_benchmark run \
  --gotools "$GOTOOLS_DATA_DIR" --gotools-suite "$dir/gotools-$suite.json" \
  --mode initial-values --budget 100000000 --runs 2 --output "$out"
```

Save the first output path as `baseline`. Rebuild for the candidate and repeat with the same suite and CPU. Compare the two snapshots locally.

```sh
python3 -m scripts.benchmarks.spec_benchmark compare "$baseline" "$out"
```

Tiered runs use fresh processes without a warm-up. Check completion counts and exact first moves including ko. The timing comparison takes the geometric mean of per-problem time ratios for matching complete results only. Negative changes indicate speedups. Work counters are summed and peak RSS uses the maximum. Oversize boards yield `Unsupported` and unfinished values yield `Unknown`.
