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
| [v1-web](https://github.com/gasin/golver/tree/v1-web) · `bdf74b4` | Website before migration. Use for production rollback. |
| Golver 2.0.0 | Implements [Tsumego Specification 2.0.0](SPEC_SEARCH.md#repetition). |

The v1 tags differ by eight commits, including search and practice navigation changes.
Use the full tagged checkout to reproduce a v1 release. The optional core-only comparison build does not recreate the website.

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
| Saved analysis or training data | Keep each rules version separate. Recompute first moves, optimal lines, practice replies and training labels from inputs. Check `spec_version` on Wasm results. |
| Practice link | Use the puzzle ID or shared SGF. Display numbers can change when the shortest solution changes. |

Compared with `v1-web`, the 1,476 published problems retain their IDs, diagrams,
life/death/ko classifications and best opening moves. The reply tables change for
15 of 187 corner4 problems and 67 of 1,289 corner5x4 problems.

## Tabs opened before deployment

The solver and practice pages keep their public URLs. The v2 pages load
scripts, workers, Wasm and example data under `/v2/`. A tab opened before
deployment still requests the original URLs. For the transition, the Pages
build serves those requests from the pinned `v1-web` snapshot. Reloading
the page switches to v2. A rollback to the original v1 deployment also
requires reloading any v2 tabs.

To test a deployment locally, run `bash web/build-v1-runtime.sh` after
the normal browser build. [The cutover test](../web/check-cutover.mjs)
checks both versions of direct ko and replays `corner4-f082-da-W` to
the respective terminals at moves 16 and 9 using the deployed workers.

## Cutover and rollback

1. Check the rules revision in [the benchmark manifest](../fixtures/benchmarks/spec-v2.json) against the intended specification. Confirm that the published documentation describes the version being released.
2. Run [verification](VERIFICATION.md), the [three-mode comparison](benchmarks/README.md) and the [native and Wasm build](../web/README.md#build-the-static-site). Compare v2 results with the v2 baseline.
3. Review the candidate and merge into `main`. Wait for Solver checks on the exact merge commit. Record the previous successful Pages deployment and confirm that `release/web` still points at `v1-web` before the first v2 deployment.
4. Follow the [Pages release procedure](../web/README.md#release). Verify the deployed SHA. Check a fresh page and a browser with v1 saved problems.
5. In [ten-thousand-year ko](https://golver.pages.dev/solver/?example=mannen&lang=en), pass twice. Expect a terminal ko with delays 1 and 2 and ρ = 3/2. Undo once and check that moves are available. In [bent four](https://golver.pages.dev/solver/?example=bent&lang=en), two passes give Dead. Open a practice puzzle in each collection and switch to analysis.

If a production check fails, restore the recorded `v1-web` deployment in Cloudflare Pages.
Verify the four-field ko result for KO-005 and check a saved diagram. A Pages rollback
leaves Git refs unchanged. Reconcile the production branch with a reviewed follow-up
commit before the next deployment. Keep both v1 tags fixed.
