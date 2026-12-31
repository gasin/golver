# golver

golver is a proof-based solver for Go life-and-death problems (tsumego). This branch evaluates life, death and ko under [the draft v3 rules](docs/SPEC_SEARCH.md#repetition). The public site may run a different version. Compare first moves and play out replies in your browser. Analysis runs on your device.

[Open golver](https://golver.pages.dev/?lang=en) · [Developer guide](docs/README.md) · [Release notes and migration](docs/V3_MIGRATION.md) · [Report a problem](https://github.com/gasin/golver/issues/new/choose)

## Try a position

Open [bent four in the corner](https://golver.pages.dev/solver/?lang=en&example=bent). Black plays first. The result describes **the marked white group**.

| Black’s first move | White’s result |
| --- | --- |
| Pass | Dead |
| A8 | Ko |
| D9 | Alive |

Black can kill by passing. Try A8 instead to see White’s replies, then choose **Undo** to return to the starting position. Trial moves preserve the history of play, which matters for ko and repetition.

## Problems

Choose **Problem collections** on the home page to play [generated corner problems](docs/GENERATION.md).
Any move that preserves the best value is correct. The solver replies on your device
and grades the line when it ends. Change a reply to explore a variation without a grade.
Choose **Analyze** to play both sides from the current position. **Practice** restores
your previous position and score.

## Set up your own problem

1. Open **Tsumego solver** and choose **New problem → Blank board**. On mobile, tap **+** next to the problem name to open **New problem**. Set the board size and first player, then place the stones, including the surrounding walls.
2. Choose **Target** and mark one stone in each chain you want to save or kill. All targets must be the same color. The defender needs only one of the marked chains to live.
3. Use **Area** to select a chain or a connected region of empty points. Use **Point** to select a single intersection. Select again to remove it. Include occupied points that could become playable after a capture.
4. Choose **Analyze**. Results appear as each move is solved.

An empty point outside the area still counts as a liberty. Neither player can fill it. Check for unmarked escape routes if a group lives unexpectedly. The rectangle covering all stones and playing points, with a one-point margin wherever the board allows, must fit in 128 intersections.

Use **New problem → Import SGF** to open a file or paste a diagram. The editor reads the first setup node only. Check the first player, targets and area before solving.

In **Analyze**, choose **Share** to save or copy the SGF with or without the current line. Shared links open the current position in the same mode and include the moves played, including passes.

## Interpreting results

The defender prefers **Alive** (including seki) over **Ko**, and **Ko** over **Dead**. The attacker prefers the reverse.

If the solver settles the position immediately, it shows the result with no first moves. Otherwise it evaluates each legal first move, including pass. If every move loses, all moves tie for best. The board shows them all in red.

**Unresolved** (`Unknown` in the CLI) means the solver could not establish the result. Time or memory limits can leave some moves unresolved even when the overall result is known.

Compare **U** (effective pass balance) first, then **μk** (ko threat balance). At the first difference, a higher number favors the defender. If both match, the moves tie. The solver computes U = μp + ρ/2 from the mean pass balance μp and the pass-loop ruling.

A repeated position ends play. If both players pass equally often, at least once each, and neither pays for a recapture, the solver runs an auxiliary check. Open the ruling details to see the delays or the escape decision. In the ten-thousand-year ko example, two passes give δ = 1 and 2, hence ρ = 3/2. With μp = −1/2 the pass scores Ko(1/4,0). At the start White prefers D9 and D8, tied at Ko(0,1/2). Use Undo to explore another variation.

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

## References

- D. B. Benson (1976). [Life in the Game of Go](https://webdocs.cs.ualberta.ca/~games/go/seminar/2002/020717/benson.pdf).
- Thomas Wolf (2009). [A Library of Eyes in Go, I: A Life & Death Definition Consistent with Bent-4](https://library.slmath.org/books/Book56/files/26wolf.pdf).

## License and credits

golver is available under the [MIT License](LICENSE). Positions from Thomas Wolf’s GoTools Extra Problems were used to train the [move-ordering model](models/README.md) and benchmark the solver. The database is distributed separately under [its author’s terms](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs).
