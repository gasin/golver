# Documentation

Start with [a one-move capture](../README.md#solve-an-sgf-from-the-command-line). For an unexpected answer, first check the target, area and player to move. Then follow the position through the [SGF reader](../crates/tsumego_sgf/README.md) and [solver](DESIGN.md).

## Development guides

| Task | Guide |
| --- | --- |
| Run checks or report a position | [Contributing](../CONTRIBUTING.md) |
| Build the public Wasm site or local fixture editor | [Web development](../web/README.md) |
| Choose test data | [Fixtures](../fixtures/README.md) |
| Replace the move-ordering model | [Model and training data](../models/README.md) |
| Set up Rust and Lean in the cloud | [Cloud development](CLOUD_DEVELOPMENT.md) |

## Technical references in Japanese

The [formal specification](https://gasin.github.io/tsumego-spec/introduction.html) defines how to value a game. To investigate an implementation decision, start with the corresponding reference below.

| Question | Reference |
| --- | --- |
| How does search establish a value? | [Search algorithm](SPEC_SEARCH.md) and [data structures](SEARCH_DATA.md) |
| Which moves can be skipped and when can search stop? | [Rules, assumptions and proof status](SEARCH_RULES.md) |
| How are values checked and performance measured? | [Verification](VERIFICATION.md), [baseline](benchmarks/README.md), [stage profile](benchmarks/stage-profile.md) and [history](benchmarks/history.md) |
| How are example problems generated? | [Generation and selection](GENERATION.md) |

The [game model](GAME_MODEL.md), [search design](SEARCH_DESIGN.md) and [search procedure](SEARCH.md) describe the compatibility engine. Use these for older fixtures and inputs without `XQ`.
