# Benchmark inputs

[Public suite v1](spec-v1.json) measures value, line and all first moves for 14 specification examples and seven 6×6 positions. Examples cover seki, four-component ko, resource invalidation by passing, bent four, eternal life and terminal boards. Four variants of the three original small boards vary work or outcome.

| Added 6×6 case | Change |
| --- | --- |
| [White to play](spec-v1/6x6_life_white.sgf) | Switch the original to White |
| [Black at ad, Black to play](spec-v1/6x6_black_ad_black.sgf) | Switch the white-to-play variant with Black at ad to Black |
| [Black at ae](spec-v1/6x6_black_ae.sgf) | Add a black stone at ae |
| [Black at bb](spec-v1/6x6_black_bb.sgf) | Add a black stone at bb |

The browser shares specification SGFs. Assign a new ID or suite version when changing inputs to preserve [benchmark comparability](../../docs/VERIFICATION.md#native-benchmarks).

## GoTools

Convert positions from Thomas Wolf’s `ld40000.zip` with a single-color wall. Select the largest opposite-color chain inside, breaking ties by SGF coordinate order. Use points reachable from the target without crossing the wall or exterior. Deduplicate by initial stones, target and area, then produce both turns. Ignore supplied solutions.

The 40,000 problems have personal-use and redistribution conditions. Keep originals, converted SGFs and individual results outside Git. Publish aggregate measurements only. [Official download](https://lie.math.brocku.ca/GoTools/htdocs/download.html) · [Terms](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs)
