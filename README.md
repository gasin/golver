# golver

golver is a proof-based solver for Go life-and-death problems (tsumego). It uses the [Tsumego Specification](https://gasin.github.io/tsumego-spec/introduction.html) to evaluate life, death and ko. Compare first moves and play out replies in your browser. Analysis runs on your device.

[Open golver](https://golver.pages.dev/?lang=en) · [Developer guide](docs/README.md) · [Report a problem](https://github.com/gasin/golver/issues/new/choose)

## Try a position

Open [bent four in the corner](https://golver.pages.dev/?lang=en&example=bent). Black plays first. The result describes **the marked white group**.

| Black’s first move | White’s result |
| --- | --- |
| Pass | Dead |
| A8 | Ko |
| D9 | Alive |

Black can kill by passing. Try A8 instead to see White’s replies, then choose **Undo** to return to the starting position. Trial moves preserve the history of play, which matters for ko and repetition.

## Problems

Choose **Problems** to play [generated corner problems](docs/GENERATION.md).
Any move that preserves the best value is correct. The solver replies on your device
and grades the line when it ends. Change a reply to explore a variation without a grade.

## Set up your own problem

1. Choose **Edit board → New problem**. Set the board size and first player, then place the stones, including the surrounding walls.
2. Choose **Target** and mark one stone in the group you want to save or kill.
3. Choose **Area** and mark where either player may play. Include occupied points that could become playable after a capture.
4. Choose **Analyze**. Results appear as each move is solved.

An empty point outside the area still counts as a liberty. Neither player can fill it. Check for unmarked escape routes if a group lives unexpectedly. The rectangle covering all stones and playing points, with a one-point margin wherever the board allows, must fit in 128 intersections.

## Interpreting results

The defender prefers **Alive** (including seki) over **Ko**, and **Ko** over **Dead**. The attacker prefers the reverse.

If the solver settles the position immediately, it shows the result with no first moves. Otherwise it evaluates each legal first move, including pass.

**Unresolved** (`Unknown` in the CLI) means the solver could not establish the result. Time or memory limits can leave some moves unresolved even when the overall result is known.

For two ko results, compare the two μ entries first, then the two β entries. Each pair lists passes before ko threats. At the first difference, a higher number favors the defender. See the [Tsumego Specification](https://gasin.github.io/tsumego-spec/spec/valuation.html) for the calculation.

A neural network orders moves. Depth-first proof-number search determines the result. The solver applies [move restrictions and early decisions](docs/SEARCH_RULES.md#proof-status), some of which still rely on unproven assumptions.

## Solve an SGF from the command line

Install [rustup](https://rustup.rs/) and run this from the repository root.

```sh
cargo run --release --locked -p tsumego_cli -- solve \
  --sgf fixtures/sgf/cases/one_move_capture/problem.sgf --show-initial-values
```

```text
value=Dead
move ab Dead
move pass Alive
```

Black captures White at `ab`. Passing lets White live. See the [SGF input guide](crates/tsumego_sgf/README.md) for coordinates, target groups and the required `XQ` playing area.

## License and credits

golver is available under the [MIT License](LICENSE). The [move-ordering model](models/README.md) was trained on positions from Thomas Wolf’s GoTools database. The database is distributed separately under [its author’s terms](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs).
