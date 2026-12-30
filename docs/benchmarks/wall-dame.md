# Wall-reply pruning

[D4 and D5](../SEARCH_RULES.md#hypothetical-wall-replies) restrict the defender's search candidates when an attacking wall reply can erase a stone or leave a dame fill. D4 covers single-exit plays. D5 adds multi-point regions and distant points affected by a newly connected attacking chain. The default enables both. The preservation of optimal values under repetition and ko remains experimental.

## Specification 2.0.0

Compared with main at `b8621fe` using Rust 1.94.0 release builds and the bundled model. The [public suite](../../fixtures/benchmarks/spec-v2.json) uses a budget of ten million evaluations per position and mode. The table reports total evaluations.

| Mode | Main | D4 + D5 | Change |
|---|---:|---:|---:|
| Value | 121,742 | 116,997 | −3.9% |
| ValueLine | 168,086 | 138,015 | −17.9% |
| InitialValues | 371,198 | 346,770 | −6.6% |

All 21 root values and 131 legal first-move values agreed, including all five ko components. Five representative lines changed. Four [replayed positions](../VERIFICATION.md#replayed-roots) also agreed with both rules disabled, D4 alone and both rules enabled.

Use the [public benchmark instructions](README.md#reproduce-the-comparison) in each checkout. For an isolated core test with only the default auxiliary search options enabled, run `cargo test -p tsumego_core --release --locked --no-default-features --features rho-dfpn,rho-lazy,rho-reuse`. Append `,wall-dame` to test D4 alone.

The [archived v1 comparison](https://github.com/gasin/golver/blob/d499d1f8a3c6193f1298984b1c08fea1e745e6af/docs/benchmarks/wall-dame.md#historical-measurements-under-specification-1) covers the [original suite](../../fixtures/benchmarks/spec-v1.json) and larger local problems. Its four-component ko values follow the earlier rules.
