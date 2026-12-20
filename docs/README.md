# Documentation

Start with [a one-move capture](../README.md#solve-an-sgf-from-the-command-line). For an unexpected answer, first check the target, area and player to move. Then follow the position through the [SGF reader](../crates/tsumego_sgf/README.md) and [solver](DESIGN.md).

## Development guides

| Task | Guide |
| --- | --- |
| Run checks or report a position | [Contributing](../CONTRIBUTING.md) |
| Build the public Wasm site or local fixture editor | [Web development](../web/README.md) |
| Choose test data | [Fixtures](../fixtures/README.md) |
| Replace the move-ordering model | [Model and training data](../models/README.md) |
| Run benchmarks, generate problems or train a model | [Python tools](../scripts/README.md) |

## Technical references in Japanese

The [formal specification](https://gasin.github.io/tsumego-spec/introduction.html) defines how to value a game. To investigate an implementation decision, start with the corresponding reference below.

| Question | Reference |
| --- | --- |
| How does search establish a value? | [Search algorithm](SPEC_SEARCH.md) and [data structures](SEARCH_DATA.md) |
| Which moves can be skipped and when can search stop? | [Rules, assumptions and proof status](SEARCH_RULES.md) |
| How are values checked and performance measured? | [Verification](VERIFICATION.md) and [benchmark baseline](benchmarks/README.md) (English) |
| How are example problems generated? | [Generation and selection](GENERATION.md) |
