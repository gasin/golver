# Verifying solver changes

## Tests

Install [rustup](https://rustup.rs/) and Python 3.11 or later. Run from the repository root. The public tests use the bundled weights and need no external problem database.

```sh
rustup toolchain install
cargo fmt --all -- --check
cargo test --workspace --release --locked
python3 -m unittest discover -s scripts -t . -p 'test_*.py'
python3 scripts/gotools_private.py --check-index
```

## Solver changes

[Compare the 21-position benchmark](benchmarks/README.md#reproduce-the-comparison) before measuring speed. A different optimal line can be valid when several moves tie. A changed value for any legal first move needs investigation.

### Deferred registration

Run `unresolved_moves_count_until_attached_and_attach_only_once` to check that every deferred reply counts towards the proof and attaches once. Run `free_win_is_a_one_move_proof` to check that a shortcut retains the move for later reconstruction and respects a ko ban. Use `all_output_modes_match_known_capture_repetition_and_ko_values` to check the three modes against fixed outcomes and replay the line under its original history. Tied lines may differ.

### Replayed roots

Run `replayed_ko_keeps_bans_resources_and_revisits_for_all_replies` to compare all three modes after trial moves. The test includes an empty prefix, two passes, four passes and ko recaptures. It compares each legal move with a separate continuation and replays the returned line to its terminal value.

Compare dynamic expansion with direct df-pn using `registered_and_graph_free_dfpn_agree_after_a_replayed_move`. Run `a_late_proof_cannot_cross_an_active_ancestor` and `child_proofs_respect_revisits_resets_and_the_active_ko_phase` to check proof reuse. Run `detail_budget_can_expire_after_the_value_is_known` to distinguish incomplete output from an unknown value.

### Checking all first moves

Compare [df-pn](SPEC_SEARCH.md#proof-number-search) in value, line, all-move and split browser searches against value-only solves with each move fixed and history retained. Match all four ko components. On exhaustion, check that reported moves are unique and match completed results.

To check a changed line, replay it with [`Game::continue_after`](../crates/tsumego_core/src/solver/tsumego_spec.rs) in `InitialValues` mode. At each prefix, verify that the next move preserves the original value. Strip the CLI’s `*` suffix and let the replay determine threat use. Starting from a fresh SGF at each step would lose the history.

For example, the [baseline](benchmarks/spec-v1-three-modes.json) line for [`6x6_black_ad`](../fixtures/benchmarks/6x6_black_ad.sgf) is `ab cb bb ae bc ac ba`. At commit `d0889db`, the solver settles life after `ab cb bb ae bc`. Record the earlier cutoff separately. The last two moves cannot be replayed after that decision.

### Training pairs

Training has a separate [proof-cost collector](../models/TRAINING.md#synthetic-positions). Run `proof_cost_training_skips_closed_roots_and_unfinished_proofs` to check that terminal roots and exhausted budgets yield no spurious pairs.

## Changing move restrictions or early decisions

Record the ID, conditions, dependencies, preserved values and [proof status](SEARCH_RULES.md#proof-status). A proof needs a link and explicit coverage of histories and outputs. Tests alone leave the obligation open.

Hold board, turn, trial sequence, other rules and budget fixed. Compare whole values and each legal move including pass separately. Distinguish early termination preventing enumeration, mismatches and unresolved values. Supply reproduction steps and the violated condition for counterexamples.

Use `cargo test --release --locked -p tsumego_core --lib FILTER` to run a subset of checks. The filters below refer to the [move tests](../crates/tsumego_core/src/solver/spec_engine/tests.rs), [enclosure tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/tests.rs) and [pocket tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/pocket_oracle.rs).

### Trapped atari

[A1](SEARCH_RULES.md#trapped-atari) has a known difference from the reference search. On a 5×5 board with every point playable, place Black at `bb ac bd` and White at `aa ab bc cb db eb ec ed dd cd`. Black attacks the white chain at `aa`.

Black can take the target at `ba` on move one or three. After Black `dc`, White pass and Black `cc`, A1 first applies. Golver returns death with no legal moves. The reference search permits White `bc`, which captures `cc` and `dc` and restores the initial position and turn. White lives by a pass balance of +1.

- `trapped_atari_ends_play_before_a_reference_revisit` checks both results, including replay and all three output modes at the cutoff.
- `trapped_atari_allows_a_free_capture_after_every_defense` enumerates valid 3×3 boards with three playing areas and tests for an immediate free capture after each defense, including pass.
- `trapped_atari_is_a_board_terminal_for_both_turns` checks the terminal value, empty move list and rejection of further play.
- `trapped_atari_keeps_the_move_that_reaches_the_terminal` checks that the preceding list still includes the move that ends play.

For any [new board terminal](SEARCH_RULES.md#first-terminal-position), separate newly closed roots from changes to values or missing moves at open roots. Test trial prefixes up to the first decision.

### Multiple targets

[Target semantics and rule scope](SEARCH_RULES.md#multiple-targets) apply to the surviving markers at each node.

- `multi_chain_minimax` compares value-only and all-move searches against [direct minimax](../crates/tsumego_core/src/solver/spec_engine/captures_against_oracle.rs) on 3×2 boards. Enumerate all valid placements, marker sets with at least two initial chains, 64 move areas and both turns (20,736 roots). The oracle tests survival by literal attack sequences, checks recapture by restoring the board and keeps the full path within each resource stage. It shares stone placement and resource/revisit arithmetic.
- [Continuation tests](../crates/tsumego_core/src/solver/tsumego_spec/pruning_checks.rs) cover a merge, reoccupation after a paid recapture, and incompatible killing strategies. They also record a coverage difference. After White captures one target at `aa`, enclosure can settle death before Black’s legal `ba` recapture is displayed. Reading all replies also gives death.
- The optional corpus test disables D1–D3, R1–R4, the local life-cache projection, trapped atari (A1), enclosure (K1–K4, X1–X2), corner bent four and L1–L2 together. It retains df-pn, ordinary board checks, history handling and proof reuse. It compares the root and every legal first move, including pass and the full ko tuple. An incomplete run fails the check. Agreement provides differential evidence only.

From the repository root, run the optional check on all valid 3×3 corner fillings with a white wall and multiple black chains. Use `--varied` for 5,000 sampled 4×3 cases in both turns, or pass one or more corner `puzzles.jsonl` paths to check all initial black chains together.

```sh
python3 -m scripts.generation.multi_cases > /tmp/golver-multi.txt
GOLVER_MULTI_CASES=/tmp/golver-multi.txt cargo test --release --locked -p tsumego_core --lib compare_multi_corpus -- --ignored --nocapture
```

### D1–D3 and R1–R4

| Rule | Filter | Check |
| --- | --- | --- |
| D1 | `defending_dame` | Exclude dame on marked and unmarked chains. Keep every legal first move, including after trial play |
| D2 | `attack_dame` | Keep one dame per chain unless a non-dame liberty of that chain touches the attacking wall inside the search area. Test disconnected dame, unmarked chains and merges. Report every legal first move and preserve separate ko recaptures |
| D1, D2 | `point_dame` | Check both sides before and after target chains merge. Keep moves next to potential eyes and report all legal first moves even when the search omits them |
| D3 | `small_target_eyes` | Keep fills and captures with multiple surviving markers, including after a merge. Resume pruning at one marker. Trial moves and first moves remain legal |
| R1 | `outside_the_search_region` | First moves include legal placements outside the reduced area |
| R2 | `wall_cut` | Check chains absorbed by a wall extension, competing cuts, multiple markers, all first moves and trial play |
| R3 | `wall_cut` | Check defenses with and without a ko ban, both threat phases, reciprocal cuts, multiple markers, all first moves and trial play |
| R4 | `board_builder::tests::wall_` | Merge sealed layouts, distinguish a reachable notch and protect multiple markers, ko recapture points, trial stones and solution boards |

### K1 and K4

Use `suicide_bridge` for the [virtual wall](TERMINAL.md#virtual-walls) and small-corner tests. Check priority for two chains over one and immediate connection against every reply. Exclude defensive captures at the bridge and conflicting spare liberties.

Enumerate empty, attacking and defending points in 3×3 and 4×3 corners bounded on the right and bottom by attacking walls. Try each legal defending chain as target. Among death decisions check K4 reservations, K1 virtual merges and capturable exterior attackers. Leave one point vacant at a time and verify surrounding reachability, regional liberty sets, exclusion of target dame and agreement with chain-by-chain merging.

- Test actual capture from both turns against every legal defense including pass. Disable early cutoffs, pruning and proof tables.
- As for X2, allow unlimited immediate defensive ko recaptures. Attack cannot pass and can take a nontarget only once while connecting to a friendly chain.
- If inconclusive, start with empty history and no ban at each of three resource stages. Apply revisit rules. While threats remain, restrict attack to capture of the target, wall contact or pass. Require actual capture within 26 plies in this test.

### K2 and K3

Use `closed_dame::tests` for the reservation tests. Check that the solver rejects reuse of points within or across layers. For shared intermediate chains and three-layer examples, play reserved connections against every defense including pass until capture or insufficient eye potential against actual walls. Earlier revisit history is excluded.

### L1 and L2

`resuming_after_generation_matches_a_fresh_board_check` enumerates 3×3 layouts with legal chains. It checks both turns, one or all target chains, the full board and one restricted move mask per layout. Compare each early decision or resumed result with a fresh board check with caching disabled.

For [L1](TERMINAL.md#independent-and-shared-eyes), use `two_point_eye`, `the_other_chain` and `a_shared_pair`. Check that either chain can supply the second eye and both chains must touch both points.

For [L2](TERMINAL.md#local-life), use `live_pocket`. Check legal single-chain enclosures up to six points at center, edge and corner using real captures. Check table lookup, conflicting death shapes and excluded nonadjacent attackers. In the five-point example, waiting answers both attacks even where playing first loses. Outside sequences and arbitrary histories remain untested.

### X1 and X2

Use `only_the_middle_pair` to check X1 in both turns. For [X2](TERMINAL.md#pocket-table), use `pocket_oracle`. Compare all 307 shapes against center recursion with and without dame. For every orientation at center, edge and corner, check actual capture from both turns with zero to two simple outside dame and the attack limits above. Exterior false eyes with ko may need further analysis.

`x2_uses_the_same_exterior_eye_test_as_smaller_pockets` varies exterior false-eye connectivity around a fixed four-point pocket. Check whether removing an attacker creates an eye. This leaves arbitrary histories and bans open.

### X2 and corner bent four

`x2_bent_four` selects only [A, B and B′](TERMINAL.md#corner-bent-four) among all orientations of four- and five-point corner L shapes with vacancies. Test both turns and all three stages without shortcuts, restrictions or proof tables. While threats remain allow only attacking passes and target captures. Require capture within 32 plies against all replies in this test alone. Also check life by answering a preceding attacking pass with pass.

## Browser checks

For browser changes, follow the [static build guide](../web/README.md#build-the-static-site). Supplying the native CLI checks 22 examples in three modes against Wasm. Try a move, pass and undo in both languages. Confirm that the board and move list agree after each step.

The browser build simulates memory exhaustion in a direct ko before and after trial passes and recapture. Compare Wasm branches split by first move and by reply against shared search.

Resuming a branch alone costs no evaluations. Report elapsed time, expanded positions and registered layouts too. At equal Wasm limits measure first notification, completion and linear memory separately.

See [benchmark metrics](benchmarks/README.md#metrics) for the work counters and [training](../models/TRAINING.md) for the move-ordering experiments.
