# SGF regression fixtures

Each [case](cases/README.md) pairs a root-node SGF with expected results. Run the [acceptance tests](../../crates/tsumego_fixtures/tests/sgf_acceptance.rs) with `cargo test --release --locked -p tsumego_fixtures --test sgf_acceptance`. For each case, the test checks loading, [game construction](../../docs/DESIGN.md#entry-points) and the expected life status, stopping at the first expected error.

[Missing XQ](cases/missing_xq/) is a valid draft but cannot be analyzed. [No liberties](cases/dead_no_eye/) is an invalid initial position. Compare [one-move capture](cases/one_move_capture/), where the target still has a liberty.

## Ko examples

| Position | Fixture |
| --- | --- |
| Direct ko | [ordinary_ko_model](cases/ordinary_ko_model/) |
| Two-stage ko | [two_stage_ko_reference](cases/two_stage_ko_reference/) |
| False two-stage ko | [false_two_stage_ko_reference](cases/false_two_stage_ko_reference/) |
| Bent four in the corner | [bent_four_reference](cases/bent_four_reference/) |
| One approach move | [one_approach_ko_reference](cases/one_approach_ko_reference/) |
| Two stages with an approach move | [one_approach_two_stage_ko_reference](cases/one_approach_two_stage_ko_reference/) |
| Ten-thousand-year ko | [mannen_ko_reference](cases/mannen_ko_reference/) |
| Waiting by passing | [pass_wait_ko](cases/pass_wait_ko/) |

Sources include Nihon Ki-in life-and-death examples [7-1](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-07-1.html), [10](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-10.html) and [12](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-12.html), and [diagrams 2 and 6 by Hoshikawa](https://corestoryofgo.seesaa.net/article/495016485.html).

For exact values and cross-platform checks see [static examples](../tsumego-spec.json) and the [benchmark suite](../benchmarks/README.md).
