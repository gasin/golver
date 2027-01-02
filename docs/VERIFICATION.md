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

Finish tests and builds before timing. Follow the [single-process benchmark rule](benchmarks/README.md#run-benchmarks-in-isolation) for every speed measurement, including one-off comparisons.

[Compare the 21-position benchmark](benchmarks/README.md#reproduce-the-comparison) before measuring speed. A different optimal line can be valid when several moves tie. A changed value for any legal first move needs investigation.

The [v3 reference check](V3_MIGRATION.md#verification) covers the 14 upstream diagrams, including every best move and replay of each reference line. For the larger pre-selection corpus, set `GOLVER_V3_PLAN` to the directory containing the three migration input files and run

```sh
cargo test --release --locked -p tsumego_fixtures --test v3_regression -- --ignored --nocapture
```

### Deferred registration

Run `unresolved_moves_count_until_attached_and_attach_only_once` to check that every deferred reply counts towards the proof and attaches once. Run `free_win_is_a_one_move_proof` to check that a shortcut retains the move for later reconstruction and respects a ko ban.

### Replayed roots

Run `cargo test --release -p tsumego_core wall_replies_preserve_exact_values_after_replay`
with default features to compare D4 and D5 disabled, D4 alone and both enabled.
The four [wall fixtures](../fixtures/tsumego-spec.json) cover a capture, a single
dame, a connected area and a distant wall connection. Each starts from the
diagram and replays `prefix` (`null` means pass). The pair `wall_reply` gives the
defensive move and the wall extension. Check that the intended rule removes the
move from search while its exact value remains available in the legal move list.
The migration corpus supplies the expected root and move values.
These comparisons test agreement on the selected histories and do not prove
dominance for arbitrary histories.

Run `replayed_ko_keeps_bans_resources_and_revisits_for_all_replies` to compare all three modes after trial moves. The test includes an empty prefix, a balanced pass pair, rejection of further passes and paid ko recaptures. It compares each legal move with a separate continuation and replays the returned line to its terminal value.

Compare dynamic expansion with direct df-pn using `registered_and_graph_free_dfpn_agree_after_a_replayed_move`. Run `a_late_proof_cannot_cross_an_active_ancestor` and `child_proofs_respect_revisits_resets_and_the_active_ko_phase` to check proof reuse. Run `detail_budget_can_expire_after_the_value_is_known` to distinguish incomplete output from an unknown value.

### Checking all first moves

Compare [df-pn](SPEC_SEARCH.md#proof-number-search) in value, line, all-move and split browser searches against value-only solves with each move fixed and history retained. Match both ko components. On exhaustion, check that reported moves are unique and match completed results.

CI runs `public_benchmark_lines_preserve_the_value_at_every_ply` on every entry in the [public suite](../fixtures/benchmarks/spec-v3.json). It compares all three modes, verifies that each step preserves the root value under its original history and requires the line to end with no legal moves. Tied alternatives are valid.

To check a changed line, replay it with [`Game::continue_after`](../crates/tsumego_core/src/solver/tsumego_spec.rs) in `InitialValues` mode. At each prefix, verify that the next move preserves the original value. Strip the CLI’s `*` suffix and let the replay determine threat use. Starting from a fresh SGF at each step would lose the history.

For example, the [baseline](benchmarks/spec-v1-three-modes.json) line for [`6x6_black_ad`](../fixtures/benchmarks/6x6_black_ad.sgf) is `ab cb bb ae bc ac ba`. At commit `d0889db`, the solver settles life after `ab cb bb ae bc`. Record the earlier cutoff separately. The last two moves cannot be replayed after that decision.

### Training pairs

Training has a separate [proof-cost collector](../models/TRAINING.md#synthetic-positions). Run `proof_cost_training_skips_closed_roots_and_unfinished_proofs` to check that terminal roots and exhausted budgets yield no spurious pairs.

## Changing move restrictions or early decisions

Record the role, ID, conditions, dependencies, preserved values and [proof status](SEARCH_RULES.md#proof-status). Use **Proven** only with a linked proof covering that scope. For **Assumed**, give the supporting argument. For **Experimental**, identify the gap and the cases that could expose it.

Hold board, turn, trial sequence, other rules and budget fixed. Compare whole values and each legal move including pass separately. Distinguish early termination preventing enumeration, mismatches and unresolved values. For each counterexample, give the input, fixed moves, solver and reference outcomes, and the precise claim that fails. Keep the case as a regression test.

| Role | What to compare with the rule disabled |
| --- | --- |
| [Board terminal](SEARCH_RULES.md#board-terminals) | Compare the first cutoff with the reference continuation, including possible returns to earlier positions. Check the empty list and rejection of further trial moves |
| [Move pruning](SEARCH_RULES.md#move-pruning) | At open nodes check that the retained candidates include a reference optimum after all restrictions. Check every legal first move and fixed trial prefix separately |
| [Value shortcut](SEARCH_RULES.md#value-shortcuts) | Check the value under the same history and confirm that first moves and trial play remain available |
| [State reduction](SEARCH_RULES.md#state-reduction) | Compare continuations from merged layouts, including ko bans, surviving markers and later revisits |

Use `cargo test --release --locked -p tsumego_core --lib FILTER` to run a subset of checks. The filters below refer to the [move tests](../crates/tsumego_core/src/solver/spec_engine/tests.rs), [enclosure tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/tests.rs) and [pocket tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/pocket_oracle.rs).

### Multiple targets

[Target semantics and rule scope](SEARCH_RULES.md#multiple-targets) apply to the surviving markers at each node.

- `multi_chain_minimax` compares value-only and all-move searches against [direct minimax](../crates/tsumego_core/src/solver/spec_engine/captures_against_oracle.rs) on 3×2 boards. Enumerate all valid placements, marker sets with at least two initial chains, 64 move areas and both turns (20,736 roots). The oracle tests survival by literal attack sequences, checks recapture by restoring the board and keeps the full path until the first revisit. It shares stone placement and resource/revisit arithmetic.
- [Continuation tests](../crates/tsumego_core/src/solver/tsumego_spec/pruning_checks.rs) cover a merge, reoccupation after a paid recapture, and incompatible killing strategies. After White captures one target at `aa`, K1 now ends play with an empty list. Disable enclosure to check Black’s legal `ba` recapture and compare all replies with the reference.
- `merged_targets_need_only_one_survival_check` checks the cost of a merge. `local_eye_links_agree_with_a_full_flood` compares the diagonal shortcut against a flood on small boards and across a 64-bit word boundary.
- `separated_rooms_combine_atari_and_enclosure` checks A1 and K1 together in both spatial orders against search with early death disabled. `playing_on_the_wall_can_split_a_joint_check` checks that a real wall extension can create this cutoff.
- `life_check_does_not_simulate_an_unrelated_capture` checks survival in a single evaluation despite a capturable target across the wall. `a_real_wall_must_separate_the_other_targets` checks that the second target can still live.
- `losing_a_chain_can_open_external_air_for_another_target` checks three first moves on two 4×3 shapes. Extending the enclosure through all targets outside the move mask preserved the root optimum but turned life into ko twice and death once.
- The corpus tests disable D1–D5, R1–R4, the local life-cache projection, trapped atari (A1), enclosure (K1, K2, K4, X), corner bent four and L1–L3 together. They retain df-pn, ordinary board checks, history handling and proof reuse. They compare the root and every legal first move, including pass and the full ko tuple. An incomplete run fails the check. Agreement provides differential evidence only.

For a [joint enclosure](TERMINAL.md#sealed-components) at the root, require the same death value as the reference and no first moves. If the reference has legal moves, reopen the root by disabling enclosure and compare the full move list as well. For a miai cutoff, require life and an empty move list, then compare the full list with L3 disabled. The `sealed_groups` tests cover separate rooms, one or two direct liberties, immediate recapture and ko, and a blocked wall connection. Test the same room with one marker and with both chains marked. In an invaded pocket, verify that a blocked path from the vacancy cannot hide a connection from the enclosing chain.

CI enumerates 729 fillings of a 4×3 corner in both turns with every black chain targeted. White `aa` can take `ba` alone while the black chain at `ab` retains a liberty. On nonterminal White-to-play roots the test also compares positions after `aa` and, when play continues, after Black's paid recapture at `ba`. The test requires ko outcomes among both root and move values and at least one recapture.

```sh
export GOLVER_MULTI_CASES=$(mktemp)
python3 -m scripts.generation.multi_cases --ko > "$GOLVER_MULTI_CASES"
cargo test --workspace --release --locked --lib compare_multi_ko_corpus -- --ignored --nocapture
```

From the repository root, run the optional check on all valid 3×3 corner fillings with a white wall and multiple black chains. Use `--varied` for 5,000 sampled 4×3 cases in both turns, or pass one or more corner `puzzles.jsonl` paths to check all initial black chains together.

```sh
python3 -m scripts.generation.multi_cases > /tmp/golver-multi.txt
GOLVER_MULTI_CASES=/tmp/golver-multi.txt cargo test --release --locked -p tsumego_core --lib compare_multi_corpus -- --ignored --nocapture
```

## Board terminal tests

### Trapped atari

[A1](SEARCH_RULES.md#trapped-atari) can change the result after a fixed sequence. On this 5×5 board every point is playable. Black attacks the white chain at `aa`.

```sgf
(;SZ[5]PL[B]AB[bb][ac][bd]AW[aa][ab][bc][cb][db][eb][ec][ed][dd][cd]TR[aa]XQ[aa][ba][ca][da][ea][ab][bb][cb][db][eb][ac][bc][cc][dc][ec][ad][bd][cd][dd][ed][ae][be][ce][de][ee])
```

| Starting point | With A1 | Reference play |
| --- | --- | --- |
| Initial position | Black can capture at `ba` | Black can capture at `ba` |
| After Black `dc`, White pass, Black `cc` | Death. Play ends immediately. | Life. White plays `bc`, taking `cc` and `dc`. |

White restores the initial stones and turn. The pass balance of +1 decides the revisit for White before Black can capture. Black could have played `ba` on move one or three. Fixing those moves removes both opportunities. The discrepancy concerns the value of this continuation. The initial optimum agrees in this example.

- `trapped_atari_ends_play_before_a_reference_revisit` checks both results, including replay and all three output modes at the cutoff.
- `trapped_atari_allows_a_free_capture_after_every_defense` enumerates valid 3×3 boards with three playing areas and tests for an immediate free capture after each defense, including pass.
- `trapped_atari_is_a_board_terminal_for_both_turns` checks the terminal value, empty move list and rejection of further play.
- `trapped_atari_keeps_the_move_that_reaches_the_terminal` checks that the preceding list still includes the move that ends play.

### Miai before a revisit

Black defends `da` on a 7×7 board. Both `ba` and `fa` have liberties outside the playing area.

```sgf
(;SZ[7]PL[B]AB[ba][da][fa]AW[ea][db][fb][dc][fc][ed]TR[da]XQ[ba][ca][da][ea][fa][eb][ec])
```

On this 9×9 board Black defends the chains marked at `ba` and `fa`. The pair Black later forms at `eb` and `ec` has no marker.

```sgf
(;SZ[9]PL[B]AB[ba][ca][da][fa][ga][ia][ab][bb][cb][gb][hb][ib][bc][bd]AW[ea][db][fb][cc][dc][fc][gc][hc][ic][cd][dd][ed][fd][gd][hd][id][be][ce][de][ee][fe][ge][he][ie][af][bf][cf][df][ef][ff][gf][hf][if]TR[ba][fa]XQ[aa][ba][ca][da][fa][ga][ha][ia][ab][bb][cb][eb][gb][hb][ib][ac][bc][ec][ad][bd][ae][ea])
```

Both examples follow the same moves. Black can secure life immediately at the first visit by playing `ca` on the 7×7 board or `ad` on the 9×9 board. The trial sequence starts with `ec` instead.

| History | Golver with L3 | L3 disabled or reference search |
| --- | --- | --- |
| Initial position | Alive | Alive, with identical values for all first moves |
| Black `ec`, White pass | Alive, including Black `eb` | Alive, but Black `eb` gives death |
| Black `eb` captures White `ea` | Alive by miai at `ca` and `ea` or at `ad` and `ea`, respectively. Play ends here. | Dead because White can play `ea` |
| White `ea` captures Black `eb` and `ec` | Rejected as a move after the end | Revisit of move zero with pass balance −1. Black dies. |

Run `miai_connection_ends_play_before_a_reference_revisit`, `miai_extension_ends_play_before_a_reference_revisit` and `trapped_atari_ends_play_before_a_reference_revisit` together. All three exercise the [same precedence rule](SEARCH_RULES.md#classifying-differences-involving-a-revisit). The fourth move exists only in the comparison search.

### K1 and K4

Use `suicide_bridge` for the [virtual wall](TERMINAL.md#virtual-walls) and small-corner tests. Check priority for two chains over one and immediate connection against every reply. Exclude defensive captures at the bridge and conflicting spare liberties.

Enumerate empty, attacking and defending points in 3×3 and 4×3 corners bounded on the right and bottom by attacking walls. Try each legal defending chain as target. Check the pointwise dame predicate separately from whole-region dame. Only whole dame regions must be disjoint from components containing potential eyes. For death decisions with a K4 reservation or where excluding defending stones removes the last nonadjacent pair, run the following checks.

- Test actual capture from both turns against every legal defense including pass. Disable early cutoffs, pruning and proof tables.
- Allow unlimited immediate defensive ko recaptures. Attack cannot pass and can take a nontarget only once while connecting to a friendly chain.
- If inconclusive, start with empty history and no ban with and without paid recaptures. Apply revisit rules. When paid recaptures are enabled, restrict attack to capture of the target, wall contact or pass. Require actual capture within 26 plies in this test.

### K2 — Two-point connections

Use `closed_dame::tests` for [two-point connections](TERMINAL.md#two-point-connections). Check that chains can share a predecessor but never a reserved point, within or across layers. For the two- and three-layer examples, play reserved connections against every defense including pass until capture or insufficient eye potential against actual walls. Earlier revisit history is excluded.

The test `shared_room_extends_the_wall_across_target_chains` covers multiple surviving chains, one shared K4 bridge with distinct spares, and a two-layer K2 connection. Check that a route out of the move region prevents K1. The `room_geometry` test checks removal of each eye candidate. The `defenders_are_paths` test distinguishes a usable path from a vacant eye.

### L1 through L3

`resuming_after_generation_matches_a_fresh_board_check` enumerates 3×3 layouts with legal chains. It checks both turns, one or all target chains, the full board and one restricted move mask per layout. Compare each early decision or resumed result with a fresh board check with caching disabled.

For [L1](TERMINAL.md#independent-and-shared-eyes), use `two_point_eye`, `the_other_chain` and `a_shared_pair`. Check that either chain can supply the second eye and both chains must touch both points.

For [L2](TERMINAL.md#local-life), use `live_pocket`. Check legal single-chain enclosures up to six points at center, edge and corner using real captures. Check table lookup, conflicting death shapes and excluded nonadjacent attackers. In the five-point example, waiting answers both attacks even where playing first loses. Outside sequences and arbitrary histories remain untested.

For [L3](TERMINAL.md#miai-for-life), run `miai` and `exhaustive_small_boards_and_restricted_move_domains`.

- Among the same enclosures with at least one point away from the target, 48 edge and 168 corner placements pass. Check every legal invasion with actual captures. At least one reply must survive repeated attack without further defense, and at least two must do so after pass.
- The 3×3 enumeration and 4×4 sample cover 64,529 capture queries. After ruling out two existing eyes, enumerate all playable liberties and check that the candidate filter retains every winning reply, even a lone one. Compare L3 with the availability of a certified reply after every legal attack and pass. In 930 cases L3 applies while unconditional life fails. Play each certified reply still available. The target must survive unlimited attacks. The oracle plays out captures without early board rules.
- `miai_life_accepts_one_connection_only_when_attack_cannot_play_it` checks both turns with a single protected connection. It also checks two ways the opponent can play at a surrounded point, by capturing a stone or connecting to a chain with air.
- `miai_lone_reply_excludes_the_played_point_from_attackers_air` checks a neighboring attacker with and without a second local liberty. The connection point itself disappears as a liberty when occupied.
- `miai_lone_reply_can_secure_eyes_without_outside_air` checks a protected connection that captures an attacker and secures two independent eyes on a full board.
- Cover a seven-point path, a single split, an open boundary, a shared connection point, eyes supplied by different chains, an attacker deep in a sealed eye and a choice between making an eye and connecting to an unmarked partner.
- Test both turns, multiple targets, entry into a terminal and rejection of further moves. Replay the five-move prefix of `corner5x4-71118-ba-B` with and without L3. Check the two [revisit examples](#miai-before-a-revisit) separately. Board tests alone cannot establish equivalence for arbitrary histories.

For the [single protected reply experiment](benchmarks/README.md#a-single-protected-reply-in-l3), a separate differential run used all 3×3 stone layouts and 200,000 deterministic samples each on 4×4 and 5×5. It tried full and restricted move areas and checked one representative per marked chain. In 5,212 newly decided cases, the same free placement led to life under the previous board rules after all 25,906 legal attacks including pass. Of these attacks, 220 created a ko ban elsewhere. For the 23,023 responses with at most nine original playable vacancies, a separate search played out attacks without defensive replies or early terminal checks.

The same run checked both turns with the single-reply rule disabled, first with one marker and then with a marker on every defending chain where applicable. After excluding positions already decided by another target, all 15,260 comparisons yielded life both from a fresh start and after a pass. These tests cover a particular prefix and leave the [general history question](SEARCH_RULES.md#first-terminal-position) open.

### X — At most one eye

Use `pocket_oracle` to check [X](TERMINAL.md#at-most-one-eye) and its interaction with K1.

- Compare the table against the central-board recursion on all 307 shapes, with and without outside dame. For each orientation at the center, edge and corner, check actual capture from both turns with zero to two simple outside dame and the attack limits above.
- Check that all 14 four-point paths with two middle attackers use the table. A path spanning opposite edges must remain undecided by X in both directions. Run `only_the_middle_pair` for both turns and all attacker pairs on representative paths.
- For [required connections](TERMINAL.md#required-connections-inside-a-pocket), `joining_a_cut_off_rim` checks an essential cut and a bypass. The optional `compare_pocket_links` test disables this reduction and solves newly decided positions for both turns. It keeps the other search rules enabled.
- Vary exterior false-eye connectivity around a fixed four-point pocket in `table_and_direct_shapes_use_the_same_exterior_eye_test`. Check whether removing an attacker creates an eye. With unprotected attackers in two pockets, check that a false eye counts as zero and that opening a route around it restores a possible second eye. Test the virtual wall in `a_protected_intruder` and compare the result with enclosure disabled. In `partial_capture_closes`, verify the paid recapture in the reopened position. Use `an_open_room_uses_wall_fill` to check the wall fill against direct minimax from both turns. Arbitrary histories, ko bans and exterior ko remain open.

## Move pruning tests

| Rule | Filter | Check |
| --- | --- | --- |
| D1 | `defending_dame` | Exclude dame on marked and unmarked chains. Keep every legal first move, including after trial play |
| D2 | `attack_dame` | Keep one dame per chain unless a non-dame liberty of that chain touches the attacking wall inside the search area. Test disconnected dame, unmarked chains and merges. Report every legal first move and preserve separate ko recaptures |
| D1, D2 | `point_dame` | Check the point test on both sides for unmarked chains and before and after target chains merge. Keep D5 restricted to whole regions. Keep moves next to potential eyes. At the root and after pass, check that all legal moves appear and solve each filtered point independently with the same history |
| D3 | `small_target_eyes` | Keep fills and captures with multiple surviving markers, including after a merge. Resume pruning at one marker. Trial moves and first moves remain legal |
| R1 | `outside_the_search_region` | First moves include legal placements outside the reduced area |
| R2 | `wall_cut` | Check chains absorbed by a wall extension, competing cuts, multiple markers, all first moves and trial play |
| R3 | `wall_cut` | Check defenses with and without a ko ban, both threat phases, reciprocal cuts, multiple markers, all first moves and trial play |

## Value shortcut tests

### Corner bent four

`corner_bent_four` selects only [A, B and B′](TERMINAL.md#corner-bent-four) among all orientations of four- and five-point corner L shapes with vacancies. Test both turns with and without paid recaptures without shortcuts, restrictions or proof tables. With paid recaptures enabled, allow only attacking passes and target captures. Require capture within 32 plies against all replies in this test alone. Also check that a second pass leads to death under the auxiliary ruling. Check that a single pass leaves the shortcut available without generating replies. The test `bent_four_counts_as_one_eye_with_or_without_a_ko_ban` covers an additional target, an outside liberty, both turns, a ko ban and a separate eye.

## State reduction tests

| Rule | Filter | Check |
| --- | --- | --- |
| R4 | `board_builder::tests::wall_` | Merge sealed layouts, distinguish a reachable notch and protect multiple markers, ko recapture points, trial stones and solution boards |

## Browser checks

For browser changes, follow the [static build guide](../web/README.md#build-the-static-site). Supplying the native CLI checks 22 examples in three modes against Wasm. Try a move, pass and undo in both languages. Confirm that the board and move list agree after each step.

The browser build simulates memory exhaustion in a direct ko before and after trial passes and recapture. Compare Wasm branches split by first move and by reply against shared search.

Resuming a branch alone costs no evaluations. Report elapsed time, expanded positions and registered layouts too. At equal Wasm limits measure first notification, completion and linear memory separately.

See [benchmark metrics](benchmarks/README.md#metrics) for the work counters and [training](../models/TRAINING.md) for the move-ordering experiments.
