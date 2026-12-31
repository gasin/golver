# Problem generation and practice

The [Problems page](../web/practice/) uses starting positions from [collections/](../collections/).
The [Rust generator](../crates/tsumego_generator/) enumerates a corner on a 9×9 board.
The [Python tools](#generate-and-rescore) sample other shapes independently.

## Where to make changes

| Task | Source |
| --- | --- |
| Enumerate shapes and choose targets | [shape.rs](../crates/tsumego_generator/src/shape.rs) |
| Filter candidates and remove duplicates | [selection.rs](../crates/tsumego_generator/src/selection.rs) |
| Schedule solver jobs and resume a batch | [checkpoint.rs](../crates/tsumego_generator/src/checkpoint.rs) |
| Export stable IDs, setups and answers | [collection.rs](../crates/tsumego_generator/src/collection.rs) |
| Rank automatic replies and order problems offline | [plan.mjs](../web/practice/plan.mjs) |
| Load collections, generate replies or replay stored ones | [collection.mjs](../web/practice/collection.mjs) |
| Validate and serialize reply tables | [books.mjs](../web/practice/books.mjs) |
| Package the site or a standalone HTML file | [build.mjs](../web/practice/build.mjs) |
| Handle play, undo and grading in the browser | [play.js](../web/practice/play.js) and [worker.js](../web/practice/worker.js) |

## Generate a 4×4 corner collection

Run from the repository root with fresh output directories.

```sh
cargo run --locked --release -p tsumego_generator -- corner4 target/corner4 --budget 2000000 --verify-budget 5000000
cargo run --locked --release -p tsumego_generator -- export target/corner4 target/corner4-export
```

The 187 problems in the v2 input set kept their original IDs from the 264-problem run
at `493837c`. The joint opening check removed 20 entries. Solving the
remaining 244 with all black chains removed another 57 that lacked a unique
player move on ply 3 or 5. These checks ran after the original deduplication.
A new run checks candidates before deduplicating, so the set may differ.
Export requires a complete run with no unresolved positions. Review the diff
before updating the collection. Keep raw solver output under `target/`.

Each entry in [the catalog](../collections/index.json) gives the directory name,
localized titles, corner width and optional height (defaulting to the width).
In each directory, `puzzles.json` contains stable IDs and setup SGFs.
The file `expected.json` records the unique first move and exact value for
regression tests, and `run.json` records generation settings and counts.
Run metadata and reply tables must match the Wasm rules version, including collections with only life and death results. The v3 review covers the v2 input set only. See [the migration notes](V3_MIGRATION.md) for counts and archived links.

Export and practice builds also require `screen_revision = 2` and
`min_forced_decisions = 3`. Revision 1 used the same threshold but excluded
short finishes. To recover those positions, rescreen the original input
collection. Changing the revision number alone cannot restore excluded problems.

To recheck only the current entries, run the following with a fresh output path. Review `run.json` and resolve any incomplete searches before exporting.

```sh
cargo run --release --locked -p tsumego_generator -- rescreen collections/corner4 target/review4 --budget 50000000 --verify-budget 100000000
cargo run --release --locked -p tsumego_generator -- export target/review4 target/review4-export
```


A corner4 ID encodes the black placement mask, comparison point and turn, so links
survive renumbering. The file `replies.json` holds the [practice plans](#prepare-practice-replies) keyed by ID.

Open the generator’s `target/corner4/index.html` offline to review stored lines and inspect
mistakes. The same directory contains numbered initial positions in `sgf/`,
`puzzles.jsonl` (forced `steps`, full `solution`, board frames and variations),
`unresolved.jsonl` (SGF and reason) and `run.json` (limits and counts).
No Python, KataGo or source collection is required.

- `--min-stones 1 --max-stones 8` sets the inclusive range. Use `--min-stones 7`
  to select the seven- and eight-stone set independently.
- `--workers 3` runs three evaluations concurrently. Output order is deterministic.
- The default `--budget 20000` applies separately to the opening screen and
  to the forced line of a surviving candidate. The default `--verify-budget 500000`
  covers the same-point reply probes together, then each continuation and wall
  check separately. Incomplete checks go to `unresolved.jsonl`.

**Opening screen.** A winning pass or two outright winning moves rule out a
unique placement immediately. For a single outright win, the exact values of
inferior moves are immaterial. In the absence of a win, compare ko values in
full. Include legal moves outside the restricted search graph.

After a unique placement is proved, each other legal placement already loses
value. For each nonterminal mistake, replay only the reply on the solution
point to test whether it punishes the mistake. Keep the original history.
Compute the full forced line after the other filters and check its opening
and exact value against the screen. The CLI's full refutation scorer remains
available for studying the lengths of wrong lines.

Enumerate black stones in the upper-left 4×4 of a 9×9 board. White occupies
the right and bottom rim of the 5×5 corner. All 16 interior points are in XQ.
Identify diagonal reflections and test both players to move.

**Targets.** Mark one stone per initial black chain in SGF `TR`. Black lives
if any of those chains lives. Capturing all of them kills Black. A captured
target stays lost even if Black later plays on the same point. Use this joint
objective for every move, refutation, wall check and forced line. The first
marker identifies the largest chain, breaking ties by the first SGF point
(column, then row). This comparison point preserves the puzzle ID.

1. Require a unique optimal placement, counting pass as an alternative.
   Require a wrong placement that needs a reply away from the solution point,
   as defined under “Forced moves and refutations”.
2. Replace one black stone touching the wall with a white stone. Test the
   remaining black chains together. If any eligible replacement preserves
   the unique opening and exact value, reject the original.
3. Solve the opening again for the largest chain alone. Require the same
   unique move and exact value, including both ko components. Include
   pass. Skip this check for a single chain. Count a difference at this step
   as `joint_opening_changed` and an unfinished check as `unresolved`.
4. Require **one correct player move on plies 1, 3 and 5** along the selected
   optimal replies. Among value-preserving replies, choose the longest run
   of consecutive unique decisions for the starting player. A shorter
   alternative, including two passes after the opening, does not disqualify
   the problem.
   A pass counts as a move. The fifth ply may end the game. Reject shorter
   forced runs as `early_choice` before merging or comparing solutions.
5. Complete the forced line with one optimal continuation. Merge matching
   positions after the first move, including surviving target chains and
   the ko ban. Then remove lines contained in a retained line. Containment
   requires the same exact value and a contiguous sequence
   with matching colors, allowing a diagonal reflection. Starting stones and
   refutations may differ. This is a collection heuristic only.
6. Prefer longer solutions, then higher forced scores, fewer black stones,
   lower placement masks (bit 0 is aa, bit 1 is ab), then Black to play.
   Selection runs across the entire requested range.

## Generate a 5×4 corner collection

The `corner5x4` command uses the same filters and budgets as `corner4`.
The move area covers five columns and four rows. A diagonal reflection swaps
the dimensions, so enumeration tests both turns on every mask. With one to
eight black stones this gives 263,949 masks and 527,898 starting positions.

```sh
cargo build --release --locked -p tsumego_generator
target/release/tsumego_generator corner5x4 target/pilot \
  --limit 1024 --budget 2000000 --verify-budget 5000000 \
  --checkpoint target/rect-screens
```

For all 251,940 starting positions with exactly eight black stones, omit
`--limit` and add `--min-stones 8 --max-stones 8`. Open `target/pilot/index.html`
to review the stored line and mistakes offline. Use the single-file practice
build below to keep playing past the first non-unique decision.
The v2 input for the 5×4 collection used exactly seven black stones. Both turns on
77,520 placements gave 155,040 positions. The initial screening and verification
budgets were 10 million and 50 million evaluations. Twelve positions needed
a retry at 50 million and 100 million. No unresolved positions remained.
After filtering and deduplication, 1,289 problems qualified. Rechecking those
positions with the component death test left 1,287. Two now end on ply 3
even under the longest forced reply. The generator counts them under
`early_choice` because they no longer require three player decisions.

**Similarity to 4×4.** Move the right wall in one column, removing column E
from the move area and replacing its contents with white stones. Track the
original target. Skip the comparison if it disappears, splits, or any remaining
black chain has no liberty. Reject as `same_as_4x4` if the smaller room has
the same unique opening and exact value, including the ko components. A move
in column E cannot be the opening in the smaller room. An incomplete comparison
goes to `unresolved.jsonl`. This filter compares openings, not full variations.

**Long runs.** `--offset` and `--limit` count masks in a deterministic mixed
order. Each mask includes both turns. To resume or expand, keep the offset,
stone range and checkpoint directory, use a fresh output directory and increase
or remove the limit. Each batch saves up to 64 masks atomically. Previously
rejected positions are skipped. Raising either budget retries unresolved positions.
Candidates are rechecked before deduplicating across the entire requested range.
Do not concatenate separate samples, share a checkpoint directory between
concurrent runs or reuse it after changing solver or filtering rules.
Checkpoints record the spec version and a screening revision. Use a fresh
directory for old or incompatible files. Bump `SCREEN_REVISION` in
[checkpoint.rs](../crates/tsumego_generator/src/checkpoint.rs) when a change
within a spec version can affect which positions are rejected.

## Practice order

Show life and death problems first, shortest solutions first. Then show
ko problems by increasing pass count, breaking ties by shorter solutions.
Keep the original order for remaining ties.

For each puzzle, follow the automatic replies used during correct play.
Try all optimal player moves breadth-first until the first terminal depth,
solving beyond the stored table when necessary. Count both sides' moves
and passes. Among equally short solutions use one with the fewest passes.
Save this line offline for sorting and replay it during the build.
This changes display numbers only. Puzzle IDs and the generator ranking stay fixed.

## Prepare practice replies

The [static build](../web/README.md#build-the-static-site) packages the two
collections from the catalog. It checks the setup and unique opening against
the stored answer, then replays each saved history in Wasm to verify legality,
the required forced decisions and any terminal result. It does not search for
better moves during deployment. With the native CLI argument, the browser
build also runs [check-lines.mjs](../web/practice/check-lines.mjs). This
replays every shortest solution through the packaged worker and checks the
player moves, automatic replies, exact value and terminal position.

To check for new ties or changed values, build Wasm and run
`node web/practice/build.mjs --check-openings`. Append a collection ID to
limit the check. This read-only command solves all legal first moves of each
problem and compares the unique best move and exact value with `expected.json`.
It ignores stored replies and does not check the optimality of later moves.

Run `node web/practice/build.mjs --check-replies` to check every stored choice,
including the opening. CI runs this check on pull requests and main. It solves
each nonterminal prefix with the original history, compares the exact value
and checks the complete set of optimal moves, including tied passes. Reply
order remains a separate planning decision. Both checks accept a collection ID.

After changing solver rules, ranking or puzzles, rebuild Wasm and regenerate
the affected tables with `--plans`. This solves every opening and all histories
visited by the planner. Review the diff and commit the tables with the inputs.
The digest covers the rules version, puzzles, ranking scripts and table
contents. The build rejects a missing or mismatched `spec_version`. The
practice worker checks the embedded plan against Wasm before grading.
Changes to the solver within the same rules version still require a manual
refresh if they affect a solution or where trial play ends.

```sh
node web/practice/build.mjs --plans corner4
node web/practice/build.mjs --plans corner5x4
node web/practice/build.mjs --site web/dist-static
```

After building the site, use `--offline` to package a catalog collection
with the same IDs, numbering and verified replies as the site. Each HTML
file embeds the solver and can be opened without a server.

```sh
node web/practice/build.mjs --offline corner4 target/corner4.html
node web/practice/build.mjs --offline corner5x4 target/corner5x4.html
```

To review a new generator run before adding it to the catalog, package the run directory directly.

```sh
bash web/build-browser.sh
node web/practice/build.mjs target/corner4 target/practice.html
node web/practice/build.mjs target/pilot target/practice-5x4.html
node --test web/practice/reply.test.mjs
node web/practice/check-lines.mjs
node web/practice/check-targets.mjs target/pilot > target/targets.jsonl
```

Grade only the player's moves. Accept every move that preserves the current
optimal value, including both ko components. Replay the actual history from the setup for legality, captures and revisits. An incomplete
evaluation stops play without grading the missing result.

The player can replace the last automatic reply with any legal move, including
pass. The worker evaluates the revised history and returns the turn to the player.
While any reply differs from its automatic choice, show only the terminal
outcome and any revisit information. Skip grading and completion
marks for that line. Restoring or undoing all changed replies resumes grading.
Undo removes the player's last move and its reply together.

Show U and μk when the played line ends in ko. Show the pass ruling only at the actual terminal.
The browser remembers whether the details panel is open
when local storage is available.

The generator ranks optimal replies by consecutive forced player decisions,
then by the number of correct moves at the first choice. Longer runs and
narrower choices win. A choice beats a terminal at equal forced length.
The generator breaks ties by fewer passes, then board order with pass last.

During offline preparation, [the planner](../web/practice/plan.mjs) refines ties before
counting passes. At the first multiple-choice turn it reads **every** correct
player move through the next forced run, stopping at another choice or the
end. Sort those runs hardest first and compare them lexicographically using
the same length and width criteria. Only player turns contribute to width.
For example, forced lengths [3, 1] outrank [2, 2]. No probability of human
error is assumed. A tie may produce a different line from the review book.

The packaged plan maps exact histories (two letters per move, `--` for pass)
to all optimal moves. On automatic turns the chosen reply comes first.
Only selected paths and their common value are shipped. The worker replays
these paths without solving them again. On a miss, including a mistake or
an edited reply, it evaluates the actual history. After a mistake it prefers
an optimal reply that ends the game immediately if one exists. Otherwise
it uses the first optimal move. Undo restores the plan when the history
matches again.

## Check the other chains

The optional `check-targets.mjs` command reads a generated corner run and
writes one JSON row per puzzle in book order. It keeps the original turn,
area and first move. It solves for each initial black chain independently
and for one representative of every chain together. `common` means the
original opening belongs to every individual set of optimal moves. A chain
that lives against every attack also passes this test.

The generator compares the joint result with the largest chain alone.
Separate kills can require incompatible replies. This comparison uses the
[solver assumptions](SEARCH_RULES.md#proof-status) and covers the opening
only. Later moves can differ. The optional audit leaves existing files untouched.

Practice and the offline problem book hide the target marker. The static
build checks coverage of all initial black chains before loading replies.
Grading, hints, automatic replies and edited lines all use the same targets
from the root SGF. The separate solver view still shows its selected target.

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
Replay history at each step and compare all legal moves including pass and both ko components.

`score` counts unique moves needed by the starting player to preserve the optimum. Stop at a choice for that player or a terminal.
The generator uses the [forced-run ranking](#prepare-practice-replies) before the extra build-time comparison.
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
