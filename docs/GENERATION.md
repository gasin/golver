# Problem generation and practice

[Practice](../web/practice/) uses starting positions from [collections/](../collections/).
The [Rust generator](../crates/tsumego_generator/) enumerates a corner on a 9×9 board.
The [Python tools](#generate-and-rescore) sample other shapes independently.

## Reproduce the 4×4 corner collection

Run from the repository root with fresh output directories.

```sh
cargo run --locked --release -p tsumego_generator -- corner4 target/corner4 --budget 2000000 --verify-budget 5000000
cargo run --locked --release -p tsumego_generator -- export target/corner4 target/corner4-export
diff -ru collections/corner4 target/corner4-export
```

The checked-in run evaluated 39,788 starting positions and kept 264 problems.
Export requires a complete run with no unresolved positions. Review the diff
before updating the collection. Keep raw solver output under `target/`.

Each entry in [the catalog](../collections/index.json) gives the directory name,
localized titles and corner width. In each directory, `puzzles.json` contains
stable IDs and setup SGFs, `expected.json` records the unique first move and
exact value for regression tests, and `run.json` records generation settings and
counts. A corner4 ID encodes the black placement mask, target and turn, so links
survive renumbering. The browser build publishes only the starting positions.

Open the generator’s `target/corner4/index.html` offline to review stored lines and inspect
mistakes. The same directory contains numbered initial positions in `sgf/`,
`puzzles.jsonl` (forced `steps`, full `solution`, board frames and variations),
`unresolved.jsonl` (SGF and reason) and `run.json` (limits and counts).
No Python, KataGo or source collection is required.

- `--min-stones 1 --max-stones 8` sets the inclusive range. Use `--min-stones 7`
  to select the seven- and eight-stone set independently.
- `--workers 3` runs three evaluations concurrently. Output order is deterministic.
- The default `--budget 20000` limits the forced-line screen per starting position.
  The default `--verify-budget 500000` covers a second search with all refutations,
  then applies separately to each continuation and wall check. Only fully
  verified candidates enter selection. Higher limits can change the collection.

Enumerate black stones in the upper-left 4×4 of a 9×9 board. White occupies
the right and bottom rim of the 5×5 corner. All 16 interior points are in XQ.
Identify diagonal reflections before choosing the largest black chain, breaking
ties by the first SGF point (column, then row). Test both players to move.

1. Require a unique optimal placement, counting pass as an alternative.
   Require a wrong placement that needs a reply away from the solution point,
   as defined under “Forced moves and refutations”.
2. Reject if **any** value-preserving line ends within three plies, including passes.
3. Apply the single-stone wall replacement check described below.
4. Complete the forced line with one optimal continuation. Merge matching
   positions after the first move, then remove lines contained in a retained
   line. Containment requires the same exact value and a contiguous sequence
   with matching colors, allowing a diagonal reflection. Starting stones and
   refutations may differ. This is a collection heuristic only.
5. Prefer longer solutions, then higher forced scores, fewer black stones,
   lower placement masks (bit 0 is aa, bit 1 is ab), then Black to play.
   Selection runs across the entire requested range.

### Compute practice replies during play

The [static build](../web/README.md#build-the-static-site) verifies every opening
and value with the same Wasm module used by the solver. It builds `/practice/`
from the catalog without running the generator. To review a new run in one HTML
file, build the site first, then package the run separately.

```sh
bash web/build-browser.sh
node web/practice/build.mjs target/corner4 target/practice.html
node --test web/practice/reply.test.mjs
```

Grade only the player's moves. Accept every move that preserves the current
optimal value, including all four ko components. After a player move, replay
the actual history from the setup and choose one optimal reply. An incomplete
evaluation stops play without grading the missing result.

The player can replace the last automatic reply with any legal move, including
pass. The worker evaluates the revised history and returns the turn to the player.
While any reply differs from its automatic choice, show only the terminal
outcome and any revisit information. Skip grading, ko hints and completion
marks for that line. Restoring or undoing all changed replies resumes grading.
Undo removes the player's last move and its reply together.

At settlement, show optional ko details if either displayed value is ko.
Show the played value alone for correct answers and edited lines. For a graded
mistake, also show the starting optimum. Highlight the first differing ko
component in solver order. The browser remembers whether the panel is open
when local storage is available.

Until the player makes a mistake, prefer the reply leaving the fewest correct player moves. For ties, examine all
optimal player branches one player turn deeper at a time. At each depth, sort
the counts of correct player moves in ascending order and compare lexicographically.
For example, `[1, 3]` beats `[2, 2]`. A finished branch adds no count. When one list
is a prefix of another, prefer the longer list. Apply the same reply policy at
later automatic turns without counting the number of automatic replies.
Stop when one reply remains. Break complete ties in board reading order, pass last.

After a mistake, keep the best value in the actual continuation and prefer
a quick finish. Count moves including passes. Try to minimize the longest line
over all optimal player choices. For a forced win, Rust checks up to 100,000
evaluations across the candidate replies. For ko, the worker reads up to 128 further positions
with exact move values. If the length comparison runs out of budget, use the
first known optimal reply in board order. Undoing the mistake restores the
original policy. The page reveals the grade only at settlement.

## Generate and rescore

The sampling tools require the Python 3.10+ standard library and the golver CLI.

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

Add `--require-different-reply` to `--refutations` to exclude obvious vital points.
At least one wrong opening placement must require a reply away from the solution point.
Playing the solution point must be illegal or give the starter at least the original value.
A weaker punishment still counts if it beats that value. Immediate terminals and opening
passes do not qualify as examples. The field `different_reply_mistakes` lists qualifying placements.

## Optional selection

```sh
python3 -m scripts.generation.rank_surprises "$out/branches/puzzles.jsonl" "$out/close.jsonl" --close-ko \
  --katago "$KATAGO" --config "$KATAGO_CONFIG" --model "$KATAGO_MODEL"
```

Supply a separate KataGo executable, analysis configuration and weights. Normalize policy over legal placements and average all eight symmetries.
`--close-ko` requires ko for both lines, a mistake among the top two policy moves and forced plies 2–6 after that mistake.
The correct line also needs a unique second move below first place in policy. The filter may return no candidates.
Policy approximates intuition. Golver determines correctness.

### Find surprising replies on both lines

Replace `--close-ko` with `--hidden-replies` to look for a unique opening that the policy misses.
The policy must also miss the opponent's unique best response to that opening and the only move
that punishes the policy's favorite opening. Ties for the top policy score do not count as misses.
The first three plies of the solution must be unique. After the mistake, the opponent must make
at least two forced decisions along the recorded line. Both sequences start with three board plays.

The output records the tempting move in `policy_mistake` and the three policy evaluations
in `prior`, `reply_prior` and `punishment_prior`. The wrong line is in `refutations[policy_mistake]`.
Check visually for redundant stones and related shapes before selecting a set. A low policy
rank does not measure human difficulty.

`scripts/generation/reduce_tsumego.py` removes stones while preserving the optimum and representative line. Rescore mistakes after reduction.

### Filter replaceable stones

Run `python3 -m scripts.generation.reduce_tsumego input.jsonl output.jsonl --cli "$cli" --budget 500000 --exclude-replaceable` on scored puzzles with a unique opening placement.
For each black stone touching a white chain with an outside liberty, try replacing that stone alone with white.
Keep the turn and play area fixed. If the target marker changes color, move it to the remaining target chain only when that chain stays intact. Skip invalid setups.
Drop the original if any replacement preserves the exact outcome and unique first move. Later play may differ.
The output contains the surviving originals. An inconclusive check stops the run unless another replacement already proves the puzzle can be dropped.

### Merge converging openings

Run `python3 -m scripts.generation.reduce_tsumego input.jsonl output.jsonl --merge-after-first`
on scored problems with a unique opening placement. Put preferred problems first.
Keep the first problem for each resulting board, side to move, black target chain, play area,
ko ban and exact starting value. Reflection across the main diagonal is allowed.
This selection rule does not imply that different histories are interchangeable during search.
