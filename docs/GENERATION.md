# Experimental problem generation

Generate a black target and white wall on a 9×9 board. Score each starting player separately.
Generation and scoring require the Python 3.10+ standard library and the golver CLI. No external collection is required.

## Generate and rescore

Run from the repository root with a fresh output directory each time.

```sh
cargo build --release --locked -p tsumego_cli
cli=target/release/tsumego_cli
out=$(mktemp -d)
python3 -m scripts.generation.generate_forced "$out/base" --cli "$cli" --seed 24319 --count 500 --budget 150000 --workers 3
python3 -m scripts.generation.generate_forced "$out/branches" --cli "$cli" --pool "$out/base/puzzles.jsonl" --refutations --budget 4000000 --workers 3
```

- `puzzles.jsonl` contains problems with a unique first move. Fields include the problem (`sgf`), optimum (`value`), representative line (`steps`) and choices where uniqueness ends (`stop`, empty at a terminal).
- `--budget` covers all variations per problem. Exhaustion and inconsistent rescoring go to `unresolved.jsonl`. See `run.json` for totals.
- `--min-empty` and `--max-empty` bound initial vacancies in the area. Use `--ko-only` for ko. Combine `--pool` with `--neighbors` or `--black-neighbors` to add or remove one white or black stone respectively and rescore.

## Forced moves and refutations

For one problem run `target/release/tsumego_cli forced-line --sgf problem.sgf --budget 4000000 --refutations`.
Replay history at each step and compare all legal moves including pass and all four ko components.

`score` counts unique moves needed by the starting player to preserve the optimum. Stop at a choice for that player or a terminal.
Among optimal replies the opponent maximizes the forced sequence, preferring fewer passes on ties.
`--min-forced-replies 3` also requires unique moves on plies 2, 4 and 6.

`--refutations` counts forced replies punishing each wrong opening placement.
Stop if multiple replies worsen the starter's outcome relative to correct play, even when only one is optimal.
The player who erred preserves the new optimum. `refutations` records values and lines, `trap` the longest forced punishment and `balance` the lesser of the correct and wrong line scores.

## Optional selection

```sh
python3 -m scripts.generation.rank_surprises "$out/branches/puzzles.jsonl" "$out/close.jsonl" --close-ko \
  --katago "$KATAGO" --config "$KATAGO_CONFIG" --model "$KATAGO_MODEL"
```

Supply a separate KataGo executable, analysis configuration and weights. Normalize policy over legal placements and average all eight symmetries.
`--close-ko` requires ko for both lines, a mistake among the top two policy moves and forced plies 2–6 after that mistake.
The correct line also needs a unique second move below first place in policy. The filter may return no candidates.
Policy approximates intuition. Golver determines correctness.

`scripts/generation/reduce_tsumego.py` removes stones while preserving the optimum and representative line. Rescore mistakes after reduction.
