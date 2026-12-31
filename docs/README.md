# golver documentation

[Try a problem](../README.md#try-a-position) · [Prepare an SGF](../crates/tsumego_sgf/README.md) · [Report a result](https://github.com/gasin/golver/issues/new/choose)

## Where to start

| Task | Start here |
| --- | --- |
| Run the solver locally | [Command line](../README.md#solve-an-sgf-from-the-command-line) · [Browser build](../web/README.md#build-the-static-site) · [Fixture editor](../web/README.md#local-fixture-editor) |
| Understand a result | [Game values](../README.md#interpreting-results) · [Search rules and assumptions](SEARCH_RULES.md) |
| Change the search | [Architecture](DESIGN.md) · [Algorithm](SPEC_SEARCH.md) · [Data structures](SEARCH_DATA.md) |
| Change a board terminal | [Life and death checks](TERMINAL.md#board-checks) · [Assumptions](SEARCH_RULES.md#board-terminals) · [Tests](VERIFICATION.md#board-terminal-tests) |
| Change move pruning | [Candidate rules](SEARCH_RULES.md#move-pruning-rules) · [Preserving the optimum](SEARCH_RULES.md#move-pruning) · [Tests](VERIFICATION.md#move-pruning-tests) |
| Test a change | [Verification](VERIFICATION.md) · [Regression cases](../fixtures/README.md) · [Benchmarks](benchmarks/README.md) |
| Work with problems and models | [Generate problems](GENERATION.md) · [Model weights](../models/README.md) · [Training](../models/TRAINING.md) |

## Specification and implementation

[tsumego-spec](https://github.com/gasin/tsumego-spec) defines legal play, repetition and ko values. Its [Lean proofs](https://github.com/gasin/tsumego-spec/tree/main/proofs) cover properties of the model, including termination and uniqueness of the optimal value.

The [v3 migration](V3_MIGRATION.md) uses draft scoring with the published v2 board and repetition rules. The upstream proofs do not certify this Rust implementation. The [rule inventory](SEARCH_RULES.md#proof-status) tracks which shortcuts still need a proof that they preserve the result. The [verification guide](VERIFICATION.md) describes how we test them.

## Repository layout

| Path | Contents |
| --- | --- |
| [tsumego_core](../crates/tsumego_core) | Game state, board operations and proof search |
| [tsumego_sgf](../crates/tsumego_sgf) · [tsumego_cli](../crates/tsumego_cli) | SGF input and command-line analysis |
| [web/browser](../web/browser) · [tsumego_wasm](../crates/tsumego_wasm) | Public browser app and WebAssembly bindings |
| [tsumego_generator](../crates/tsumego_generator) · [collections](../collections) · [web/practice](../web/practice) | Corner generation, published problems and interactive practice |
| [web/local](../web/local) · [tsumego_web](../crates/tsumego_web) | Local fixture editor and native server |
| [fixtures](../fixtures) · [tsumego_fixtures](../crates/tsumego_fixtures) | Examples, benchmark inputs and regression tests |
| [models](../models) · [scripts](../scripts) | Weights, benchmarks, training and problem generation |
