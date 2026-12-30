# Golver 2.0.0

## Release notes

Golver now follows [Tsumego Specification 2.0.0](https://gasin.github.io/tsumego-spec/v2/formal-model.html).

- **Repetition ends play.** In [ten-thousand-year ko](https://golver.pages.dev/solver/?example=mannen&lang=en), pass twice to see the ruling. The solver evaluates the remaining fight automatically. You can undo a pass to try a different reply.
- **Ko values have five fields.** Resistance (ρ) breaks a tie in mean balances (μ) before timing (β). In the [complex example](https://gasin.github.io/tsumego-spec/v2/examples/carpenter.html), H1 now beats an immediate pass.
- **Trial moves reuse previous work.** The browser starts workers while loading examples and caches completed variations for undo and replay.
- **Saved positions still open.** Recompute v1 scores and replay shared lines under the new rules. See [compatibility](#compatibility) for lines that now end earlier.

## Version snapshots

| Revision | Purpose |
| --- | --- |
| [v1.0.0](https://github.com/gasin/golver/tree/v1.0.0) · `da77ce1` | Last v1 main snapshot. Use for solver comparisons. |
| [v1-web](https://github.com/gasin/golver/tree/v1-web) · `bdf74b4` | Website before migration. Use to reproduce v1 browser behavior. |
| [v2.0.0](https://github.com/gasin/golver/tree/v2.0.0) · `80e6ac6` | Implements [Tsumego Specification 2.0.0](SPEC_SEARCH.md#repetition). |

The v1 tags differ by eight commits, including search and practice navigation changes.
Use a tagged checkout for v1 comparisons. All core feature combinations now use v2 rules.

## Versioning

Golver and tsumego-spec have independent release numbers. Use `tsumego_cli --version` to see both, or `-V` for the Golver version alone.

- **Golver** follows `[workspace.package].version` in [Cargo.toml](../Cargo.toml). Run `cargo check --workspace` to refresh Cargo.lock. Tag the reviewed release commit as `v<version>` when releasing.
- **Rules** follow [`SPEC_VERSION`](../crates/tsumego_core/src/solver/tsumego_spec.rs). Change this only when adopting a different specification. Pin the expected rules version and corresponding tsumego-spec commit in [the benchmark manifest](../fixtures/benchmarks/spec-v2.json).

To check a release, use a local checkout of tsumego-spec at the pinned revision. Run from the Golver root.

```sh
cargo build --release --locked -p tsumego_cli
bash web/build-browser.sh target/release/tsumego_cli
node web/check-spec.mjs ../tsumego-spec
```

The last command compares the diagrams, root values and legal first moves against the specification in both builds. It replays each reference line in Wasm and checks the terminal result, revisit and auxiliary ruling. Other optimal lines can tie.

## Compatibility

| Input | Action |
| --- | --- |
| SGF or saved problem | Keep the diagram, target, area and turn. Solve again. The browser storage key stays `golver.saved-sgf.v1`. |
| Shared link | Keep `#v1=`, the link format. Replay from the initial setup under the receiving solver's rules. A move beyond the new terminal is rejected. Open that line in v1 to recover the original history. |
| Ko value | Replace (μp, μk, βp, βk) with a fresh evaluation in (μp, μk, ρ, βp, βk) order. Inserting zero can change the ranking. |
| Solver traces | Read the terminal ruling directly. The obsolete `deactivations` field has been removed. |
| Saved analysis or training data | Keep each rules version separate. Recompute first moves, optimal lines, practice replies and training labels from inputs. Check `spec_version` on Wasm results. |
| Practice link | Use the puzzle ID or shared SGF. Display numbers can change when the shortest solution changes. |

Of the 1,476 problems in `v1-web`, 1,474 retain their IDs, diagrams,
life/death/ko classifications and best opening moves. The stored move trees
change for 33 of 187 corner4 problems and 602 of 1,287 corner5x4 problems.
Two 5×4 links (`corner5x4-019c6-ab-W` and `corner5x4-21b06-ca-W`) no longer
open a practice problem. Both now end before the [third player decision](GENERATION.md#prepare-practice-replies).

## Deployment checks

Follow the [Pages release procedure](../web/README.md#release). Reload open tabs to pick up the runtime under `/v2/`. Check a saved problem, a shared link and a practice puzzle from each collection.

Pass twice in [ten-thousand-year ko](https://golver.pages.dev/solver/?example=mannen&lang=en). Expect ko with delays 1 and 2 and ρ = 3/2. Undo once and check that moves are available. Two passes in [bent four](https://golver.pages.dev/solver/?example=bent&lang=en) give Dead.
