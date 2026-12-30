# Balanced pass loop checks

See [repetition and auxiliary search](../../docs/SPEC_SEARCH.md#repetition) for the current rules and [verification](../../docs/VERIFICATION.md#multiple-targets) for the pruning checks.

## Check adjacent ko

Run from the repository root. The three SGFs cover both starting players. The script checks the root and all first moves, including the five ko components.

```sh
cargo build --release --locked -p tsumego_cli
python3 experiments/rho/check.py
cargo test --release --locked -p tsumego_core --lib --all-features
```

## Compare the optional no-escape shortcut

During `Limit(0)`, `rho-safety` can also certify that the defender cannot escape. One certified free attacking move suffices. At a defense node every reply must be certified. Skip this inference when a ko ban could allow a paid defense omitted by `Limit(0)`. A pending dependency never supplies a certificate.

Save the default binary before rebuilding. On Linux, compare the two builds with distinct binary names for the CSV columns.

```sh
cargo build --release --locked -p tsumego_cli
out=$(mktemp -d)
cp target/release/tsumego_cli "$out/default"
cargo build --release --locked -p tsumego_cli --features tsumego_core/rho-safety
python3 experiments/rho/compare.py experiments/rho "$out/default" target/release/tsumego_cli --rounds 3
```

The script requires complete results, warms up each binary and rotates their order. It reports work, median solve time and median peak RSS per problem. Use `--value-only` for root values. Across specification versions, `--status-only` compares move sets and life, death or ko classifications without comparing ko coefficients.

The [archived experiments](https://github.com/gasin/golver/blob/d499d1f8a3c6193f1298984b1c08fea1e745e6af/experiments/rho/README.md#draft2-performance-check) document the draft builds, their coefficient order and the measurements behind the default settings.
