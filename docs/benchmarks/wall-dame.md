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

## Historical measurements under specification 1

### Public suite

The comparison uses Rust 1.94.0 in release mode on Windows, the bundled model, and the [21 public positions](../../fixtures/benchmarks/spec-v1.json). The budget was 10 million evaluations per position and mode. The table gives total evaluations. The last column compares the new default with main at `da77ce1`.

| Mode | Main | D4 | D4 + D5 | Change |
|---|---:|---:|---:|---:|
| Value | 134,065 | 113,776 | 123,085 | −8.2% |
| ValueLine | 165,995 | 135,472 | 144,757 | −12.8% |
| InitialValues | 383,495 | 375,931 | 375,171 | −2.2% |

All three versions completed all positions. Root values and values for every legal first move agreed, including all four ko components. Five representative lines changed. D4 alone used the fewest evaluations for Value and ValueLine.

To reproduce, follow the public benchmark instructions at the corresponding revisions in separate checkouts. Use `da77ce1` for main, `ed461ff` with `--features tsumego_core/wall-dame` on the cargo build command for D4 alone, and `8785c49` for both. Use the same inputs, model, and budget for all three snapshots.

For isolated core tests, `cargo test -p tsumego_core --release --locked --no-default-features` disables both rules. Add `--features wall-dame` to test D4 alone. Workspace packages that depend on the core can enable its default features through Cargo feature unification.

### Additional local problems

The following measurements use fixed local inputs outside the public suite. Only aggregate results are included. Root Value timings are medians of three serial runs with rotating version order and a 100-million-evaluation limit. Branch totals sum independent Value runs with the move history retained. For problems 1 and 2, every legal first move including pass was tested with a 15-million-evaluation limit. All 49 values agreed across versions, including seven ko outcomes.

| Workload | Main | D4 | D4 + D5 | Change from main |
|---|---:|---:|---:|---:|
| Problem 1, root evaluations | 2,842,443 | 2,770,742 | 2,337,180 | −17.8% |
| Problem 1, root seconds | 1.789 | 1.726 | 1.461 | −18.3% |
| Problem 1, 26 first moves | 5,537,108 | 5,865,321 | 4,996,250 | −9.8% |
| Problem 2, root evaluations | 3,687,868 | 3,633,598 | 2,969,121 | −19.5% |
| Problem 2, root seconds | 2.051 | 2.004 | 1.645 | −19.8% |
| Problem 2, 23 first moves | 61,758,880 | 52,540,239 | 55,097,778 | −10.8% |
| Problem 8, 22 selected prefixes | 30,099,536 | 23,103,168 | 20,692,726 | −31.3% |

The 22 prefixes for problem 8 were previously solved examples. All completed within five million evaluations each. Two further samples compared D4 with D4 + D5. Totals include the full budget for unresolved searches. Related prefixes can overlap across samples.

| Sample | Budget per prefix | D4 solved | D4 + D5 solved | D4 evaluations | D4 + D5 evaluations |
|---|---:|---:|---:|---:|---:|
| Four continuations for each of 25 first moves | 5 million | 65/100 | 64/100 | 280,987,327 | 280,416,926 |
| All 19 candidate replies in each of two variations | 15 million | 31/38 | 31/38 | 190,843,551 | 176,439,257 |

Values agreed wherever both searches finished. The 100-prefix sample showed little difference in total evaluations and one fewer completed search with D5. The 38-prefix sample used 7.5% fewer evaluations with D5. Removing candidates can change proof numbers and the order of exploration, so the effect depends on the position and search budget.
