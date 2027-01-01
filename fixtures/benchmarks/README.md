# Benchmark inputs

[Public suite v3](spec-v3.json) measures value, line and all first moves for 14 specification examples and seven 6×6 positions. Examples cover seki, two-component ko, balanced pass loops, bent four, eternal life and terminal boards. Four variants of the three original small boards vary work or outcome.

| Added 6×6 case | Change |
| --- | --- |
| [White to play](spec-v1/6x6_life_white.sgf) | Switch the original to White |
| [Black at ad, Black to play](spec-v1/6x6_black_ad_black.sgf) | Switch the white-to-play variant with Black at ad to Black |
| [Black at ae](spec-v1/6x6_black_ae.sgf) | Add a black stone at ae |
| [Black at bb](spec-v1/6x6_black_bb.sgf) | Add a black stone at bb |

Match inputs by SGF content when comparing with [browser examples](../tsumego-spec.json). The benchmark keeps the [original eternal life position](spec-v1/chosei-001.sgf). The [browser variant](../samples/chosei-001.sgf) also places White at J8 and allows play at G9, H9 and J9. Both use the ID `chosei-001`.

The native tests use [a local copy](reference-v3.json) of the [official v3 results](https://github.com/gasin/tsumego-spec/blob/v3.0.0/fixtures/v3.json). CI checks it against the pinned revision. The [v2 manifest](spec-v2.json) preserves the earlier baseline.

Assign a new ID or suite version when changing benchmark inputs to preserve [comparability](../../docs/benchmarks/README.md#metrics).

## 詰碁王決定戦 2026

The [12 additional positions](tsumego-ou-2026.json) follow the supplied corrected diagrams in poster order. Black plays first in every problem. Black defends in 01 and attacks in 02–12. Each triangle marks one target chain. The poster's cumulative times include retries and serve only as context. These inputs carry no reference answers.

The green dots specify empty points in `XQ`. The diagrams do not mark the playable intersections under stones. For these transcriptions, include every occupied chain whose initial liberties are all green dots, so captures can reopen its points. Exclude chains with permanent outside liberties. Keep the original board sizes and orientation.

Use the [numbered benchmark command](../../docs/benchmarks/README.md#championship-positions) to run a subset. The 21-case baseline stays unchanged.

## GoTools

Convert positions from Thomas Wolf’s `ld40000.zip` with a single-color wall. Select the largest opposite-color chain inside, breaking ties by SGF coordinate order. Use points reachable from the target without crossing the wall or exterior. Deduplicate by initial stones, target and area, then produce both turns. Ignore supplied solutions.

The 40,000 problems have personal-use and redistribution conditions. Keep originals, converted SGFs and individual results outside Git. Publish aggregate measurements only. [Official download](https://lie.math.brocku.ca/GoTools/htdocs/download.html) · [Terms](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs)
