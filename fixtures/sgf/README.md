# SGF regression fixtures

Each [case](cases/README.md) pairs a root-node SGF with expected results. The loader and solver have separate responsibilities.

1. `cargo test -p tsumego_fixtures --test sgf_load` checks parsing and setup errors against `expect.load`.
2. `cargo test -p tsumego_fixtures --test sgf_acceptance` checks [game construction](../../docs/DESIGN.md#entry-points) against `expect.validate` and solves valid cases with the same value mode as the CLI and server.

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
