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

For browser changes, follow the [static build guide](../web/README.md#build-the-static-site). Supplying the native CLI checks 22 examples in three modes against Wasm. Try a move, pass and undo in both languages. Confirm that the board and move list agree after each step.

For solver changes, [compare the 21-position benchmark](benchmarks/README.md#reproduce-the-comparison) before measuring speed. A different optimal line can be valid when several moves tie. A changed value for any legal first move needs investigation.

## Changing move restrictions or early decisions

Record the ID, conditions, dependencies, preserved values and [proof status](SEARCH_RULES.md#proof-status). A proof needs a link and explicit coverage of histories and outputs. Tests alone leave the obligation open.

Hold board, turn, trial sequence, other rules and budget fixed. Compare whole values and each legal move including pass separately. Distinguish early termination preventing enumeration, mismatches and unresolved values. Supply reproduction steps and the violated condition for counterexamples.

The [K2 and K3 tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/tests.rs) prohibit reusing points within or across layers. For shared intermediate chains and three-layer examples, play reserved connections against every defense including pass until capture or insufficient eye potential against actual walls. Earlier revisit history is excluded.

Run `cargo test --release --locked -p tsumego_core --lib suicide_bridge -- --nocapture` for K4. Check priority for two chains over one and immediate connection against every reply. Exclude defensive captures at the bridge and conflicting spare liberties.

Enumerate empty, attacking and defending points in 3×3 and 4×3 corners bounded on the right and bottom by attacking walls. Try each legal defending chain as target. Among death decisions check K4 reservations, K1 virtual merges and capturable exterior attackers. Leave one point vacant at a time and verify surrounding reachability, regional liberty sets, exclusion of target dame and agreement with chain-by-chain merging.

- Test actual capture from both turns against every legal defense including pass. Disable early cutoffs, pruning and proof tables.
- As for X2, allow unlimited immediate defensive ko recaptures. Attack cannot pass and can take a nontarget only once while connecting to a friendly chain.
- If inconclusive, start with empty history and no ban at each of three resource stages. Apply revisit rules. While threats remain, restrict attack to capture of the target, wall contact or pass. Require actual capture within 26 plies in this test.

For L2 run `cargo test --release --locked -p tsumego_core --lib live_pocket -- --nocapture`. Check legal single-chain enclosures up to six points at center, edge and corner using real captures. Check table lookup, conflicting death shapes and excluded nonadjacent attackers. In the five-point example, waiting answers both attacks even where playing first loses. Outside sequences and arbitrary histories remain untested.

For X2 run `cargo test --release --locked -p tsumego_core --lib pocket_oracle -- --nocapture`. Compare all 307 shapes against center recursion with and without dame. For every orientation at center, edge and corner, check actual capture from both turns with zero to two simple outside dame and the attack limits above. Exterior false eyes with ko may need further analysis.

`x2_bent_four` selects only A, B and B′ among all orientations of four- and five-point corner L shapes with vacancies. Test both turns and all three stages without shortcuts, restrictions or proof tables. While threats remain allow only attacking passes and target captures. Require capture within 32 plies against all replies in this test alone. Also check life by answering a preceding attacking pass with pass.

`x2_uses_the_same_exterior_eye_test_as_smaller_pockets` varies exterior false-eye connectivity around a fixed four-point pocket. Check whether removing an attacker creates an eye. This leaves arbitrary histories and bans open.

## Checking all first moves

Compare [df-pn](SPEC_SEARCH.md#proof-number-search) in value, line, all-move and split browser searches against value-only solves with each move fixed and history retained. Match all four ko components. On exhaustion, check that reported moves are unique and match completed results.

The browser build simulates memory exhaustion in a direct ko before and after trial passes and recapture. Compare Wasm branches split by first move and by reply against shared search.

Resuming a branch alone costs no evaluations. Report elapsed time, expanded positions and registered layouts too. At equal Wasm limits measure first notification, completion and linear memory separately.

See [benchmark metrics](benchmarks/README.md#metrics) for the work counters and [training](../models/TRAINING.md) for the move-ordering experiments.
