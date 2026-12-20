# golver

A proof-based solver for Go life-and-death problems (tsumego). It runs in your browser via WebAssembly and has no dependency on KataGo.

[Try Sample 1](https://golver.pages.dev/?lang=en&example=generated-001) · [Browser guide](https://golver.pages.dev/help.html?lang=en) · [Formal specification (Japanese)](https://gasin.github.io/tsumego-spec/introduction.html) · [Developer docs](docs/README.md)

## What can the defender achieve?

Choose a group and a local playing area. For each legal first move, including a pass, golver asks whether the defender can live, force a ko, or be killed under best play. Try a move on the board to see the replies.

The default search uses depth-first proof-number search (df-pn). A small neural network helps decide which moves to explore first. The search determines the result. If it runs out of resources before establishing a value, the result is `Unknown`.

## Set up a position

Choose **Edit board → New problem**. Place the stones, including the surrounding walls, and set the first player. Select one **Target** stone in the group you want to save or kill. Mark the **Area** where either side may play, then choose **Analyze**.

The boundary matters. If a book assumes a surrounding wall continues off the diagram, check that your setup closes the same escape routes. Include any outside liberties where a player needs to play. A winning move outside the marked area will never be considered.

## Solve an SGF from the command line

With [rustup](https://rustup.rs/) installed, run this from the repository root. The repository pins the Rust toolchain.

```sh
cargo run --release --locked -p tsumego_cli -- solve \
  --sgf fixtures/sgf/cases/one_move_capture/problem.sgf --show-value-line
```

The [input](fixtures/sgf/cases/one_move_capture/problem.sgf) is a 3×3 board. Black can take the white corner stone by playing directly below it at `ab`. The expected result for White is **Dead**.

```sgf
(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab])
```

| Property | Meaning in golver |
| --- | --- |
| `PL[B]` | Black plays first |
| `AB[ba]AW[aa]` | Black at ba and White at aa |
| `TR[aa]` | The white stone at aa identifies the defending group |
| `XQ[ab]` | Only ab is in the playing area. List multiple points as `XQ[ab][bb]` |

**Every problem needs an explicit playing area.** `XQ` is a golver extension. When converting an existing SGF, add it to the root node and include points that may become playable after captures. The solver never infers the area from stones or `MA` marks. Only the root position is read.

Omit `--show-value-line` for the value alone, or replace it with `--show-initial-values` to evaluate every legal first move. Use `--no-cnn` to disable neural move ordering or `--model PATH` to supply weights.

Run `target/release/tsumego_cli solve --help` to see output options, move ordering, experimental strategies and training commands. The default search expands positions on demand. Remove `--on-demand` from older CLI and benchmark commands.

## Interpreting results

- The defender prefers life over ko and ko over death. For ko, the four components are the long-run averages for passes and ko threats (μ), followed by their first-order corrections (β) in the same order.
- The current solver supports up to 128 intersections after trimming unused space while retaining stones, the playing area and adjacent points.
- [tsumego-spec](https://github.com/gasin/tsumego-spec) defines game values. The implementation applies [move restrictions and early decisions](docs/SEARCH_RULES.md) during search. Some rules still rely on assumptions. We welcome [positions that challenge those rules](CONTRIBUTING.md).

## Repository layout

| Path | Purpose |
| --- | --- |
| [tsumego_core](crates/tsumego_core) | Game rules, board representation and proof search |
| [tsumego_sgf](crates/tsumego_sgf) | SGF parsing, validation and serialization |
| [tsumego_cli](crates/tsumego_cli) | Native command-line solver |
| [web/browser](web/browser) and [tsumego_wasm](crates/tsumego_wasm) | Public browser UI and WebAssembly bindings |
| [web/local](web/local) and [tsumego_web](crates/tsumego_web) | React fixture editor and native Axum server |
| [tsumego_fixtures](crates/tsumego_fixtures) and [fixtures](fixtures/README.md) | Case manifests, integration tests, examples and benchmark inputs |
| [models](models/README.md) | Move-ordering weights and their provenance |
| [scripts](scripts/README.md) | Python tools for benchmarks, training and problem generation |
| [docs](docs/README.md) | Algorithm, assumptions and verification procedures |

For native analysis with a UI, follow the [local editor setup](web/README.md#local-fixture-editor). For the public site, see the [browser build](web/README.md#build-the-static-site).

## Development and license

[Build the browser version](web/README.md) · [Explore the architecture](docs/DESIGN.md) · [Python tools](scripts/README.md) · [Run tests and contribute](CONTRIBUTING.md)

The [bundled model](models/README.md) was trained on positions from Thomas Wolf’s [GoTools database](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs). The database is distributed separately under its author’s terms.

golver is available under the [MIT License](LICENSE). Commercial use is permitted. Include the copyright and permission notices in all copies or substantial portions of the software.
