# Web clients

The [public site](https://golver.pages.dev/?lang=en) runs the Rust solver in the browser via WebAssembly. The separate [local server](#local-fixture-editor) provides an Axum fixture viewer and a React/Vite editor.

Edit [browser/](browser/) for the public solver, [practice/](practice/) for interactive problems and [local/](local/) for the native editor. Build scripts live here in `web/`. Cloudflare serves `web/dist-static/` and Axum serves `web/local/dist/`.

## Build the static site

Run from the repository root with rustup, Node.js 22 and Python 3 available. Match the wasm-bindgen CLI to Cargo.lock.

```sh
rustup toolchain install
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.108 --locked
cargo install cargo-about --version 0.9.3 --features cli --locked
cargo build --release --locked -p tsumego_cli
bash web/build-browser.sh target/release/tsumego_cli
python3 -m http.server 8000 --bind 127.0.0.1 --directory web/dist-static
```

To regenerate practice data before the complete build, run `bash web/build-browser.sh --wasm-only` followed by [the practice checks](../docs/GENERATION.md#prepare-practice-replies). The full build checks every stored plan.

The home page links to the [solver](http://127.0.0.1:8000/solver/) and the [problem collection](http://127.0.0.1:8000/practice/). Existing example and shared problem links at the site root redirect to the solver.

[Open Sample 1 locally](http://127.0.0.1:8000/solver/?lang=en&example=generated-001). The build uses a 10-million-evaluation verification budget. Passing the native CLI enables comparisons against Wasm for the value, an optimal line and the values of all legal first moves. Run `node web/bench-static-fixtures.mjs 5` after building to measure performance.

The build generates `third-party-licenses.html` from the Wasm crate's dependencies with [cargo-about](https://embarkstudios.github.io/cargo-about/). Review [about.toml](about.toml) if a new dependency requires another license.

### Problems

[Practice locally](http://127.0.0.1:8000/practice/?lang=en) with the
[generated collections](../docs/GENERATION.md). The 4×4 and 5×4 corners
use all initial black chains. [Prepare replies offline](../docs/GENERATION.md#prepare-practice-replies)
when the solver rules or collections change. The static build checks the
stored openings and replays each saved history. The practice worker solves
positions outside the table with the same Wasm binary as the solver.
In **Analyze**, the solver evaluates each legal move on demand. Both players move manually. Each move can be undone separately.
Returning to **Practice** restores the saved line, including any changed replies.
Changing problems terminates the previous worker. A worker error also discards
the instance so restarting can restore the setup and history in a fresh worker. The worker uses a 256 MiB
Wasm memory limit. Run `node --test web/browser/*.test.mjs web/practice/*.test.mjs` to test solver messages, problem transfer and reply selection.

### Browser behavior

- The language defaults to Japanese for Japanese browsers and English otherwise. The language switch saves a preference locally. The URL parameter `?lang=en` or `?lang=ja` takes precedence. Internal links carry the selected language, and links to the Tsumego Specification open the matching edition.
- The picker includes examples in specification order, two 3×3 problems and five [generated problems](../docs/GENERATION.md). New positions start on a 9×9 board.
- Choose a name when creating a problem or importing an SGF. **Save** stores the problem in this browser. Subsequent saves update the same problem without changing its name.
- SGF import reads the first setup node of the first game, up to 1 MiB. It supports square boards from 1 to 19 lines, setup stones (`AB`, `AW`), one or more same-color targets (`TR`) and the playing area (`XQ`). The [SGF input guide](../crates/tsumego_sgf/README.md#preparing-a-position) covers compressed points and duplicate properties. In editor drafts, missing `SZ` and `PL` default to 19 and Black. An absent area and an explicitly empty `XQ[]` are distinct. Comments, later moves and variations are discarded. SGF export optionally appends the current line, including passes.
- **Target** marks one stone per chain. Tap the mark to remove it or another stone in that chain to move it. One surviving chain suffices. Clear all marks to switch colors. When editing joins chains or an SGF marks one chain several times, the first mark wins. Mixed colors or marks on empty points leave imported diagrams unmarked.
- Shared URLs preserve the page and active tab. The fragment stores the starting diagram, title and moves up to the displayed position. Both practice and analysis replay the moves to restore captures, passes and ko history. Existing edit links still open the initial position in the editor. Opening a link or importing a diagram creates a draft without changing saved problems.
- Ko rows show only nonzero approach and threat advantages, using the color of the target stones as the defender. Expand a row to see the exact score. Built-in examples include the ruling from one verified optimal continuation per ko move. On live positions a fractional threat balance rules out a pass loop because the loop spends no threats. With a whole threat balance and no verified ending, the UI expresses U in equivalent approach moves without assigning a ko type. The details show (U, μk), μp, ρ, the formula U = μp + ρ/2 and μk, including zeros. Without enough evidence to separate μp and ρ, those two rows show Unknown.
- Built-in examples have precomputed results. Opening a saved problem or leaving edit mode starts analysis. Trial moves preserve the history from the original position. A new move cancels the previous calculation.
- A settled root has no moves to compare. Otherwise colors on the board and pass button show the value of each first move. The browser displays `Unknown` as **Unresolved** in English. Ko results show U and μk. A finite ruling displays ρ from the actual attack and defense delays. If the solver establishes the overall value before running out of resources, it can display that value even when some moves remain unresolved.
- Wasm previews report `golver_version` and `spec_version`. The build reads both from Wasm for the help pages. The browser reuses example results only when the rules version and value format match. Otherwise it solves the SGF again.
- A balanced pass loop ends at the repeated position. The final revisit has `reason: "balanced_pass_loop"` and a `ruling`. A finite ruling includes integer `attack` and `defense` delays. Zero includes the defender's `escaped` result. Infinite certifies infinite defender delay and does not need the other start. The optimal trace uses the same reason and ruling. Neither interface appends auxiliary moves.
- Solver and practice share the ruling display. In the mobile solver, tap the result for details. Older links that continue past a newly terminal position are rejected.

- The memory setting limits Wasm linear memory per worker to 128 MiB, 256 MiB (default), 512 MiB, 1 GiB or 2 GiB. It does not cap the whole tab. At 85% of this limit the solver stops taking new work. [Split retries](../docs/SPEC_SEARCH.md#all-first-moves-and-memory-limits) share the original 120-second deadline. The browser starts separate workers for trial moves and analysis while loading examples. It reuses each worker until cancellation, an error, a memory setting change or growth beyond 64 MiB of linear memory.
- The solver keeps the last 64 fully evaluated variations and terminal rulings in memory. Undoing or replaying a line can reuse a result only for the same starting diagram, targets, playing area, turn and complete move sequence, including passes. Changing the memory setting clears this cache.
- The Wasm preview reports surviving markers in `targets`. The input still accepts the legacy `target` when `targets` is absent. Both `initial` and `initial_progress` contain pairs of move and `{result, ko}`. The two ko fractions are strings to preserve exact comparisons. A missing complete table is distinct from an empty table at a terminal.
- With evaluation enabled, `preview_setup` and `preview_sgf` return the value alone. Use `preview_value_line` for an optimal line and `preview_initial_values` for the per-move display.

## Local fixture editor

The Axum server uses the [draft v3 rules](../docs/SPEC_SEARCH.md#repetition) for problems with `XQ`, with a limit of ten million evaluations. You can import a draft without `XQ`. Mark the playing area before requesting analysis or saving a fixture.

The navigation bar displays the running native solver’s `golver_version` and `spec_version` from `GET /api/version`.

The local fixture editor supports one target stone. To analyze several groups of the same color, use the public solver or CLI and mark one stone per group in the SGF, for example `TR[aa][cc]`.

1. From the repository root, run `cargo run --release -p tsumego_web`. The API listens on port 3000 and scans `fixtures/sgf/cases/*/case.toml`.
2. In a second terminal, run `cd web/local`, `npm ci` and `npm run dev`. Vite proxies `/api` to port 3000.
3. Open the [editor](http://127.0.0.1:5173/editor). In the initial position, Black captures White at `ab`. Choose **サーバでプレビュー** to check for `Dead`. Use **SGF を貼り付け** to paste SGF and **着手点 (XQ)** to mark the playing area.

### Write fixtures to disk

The server disables `PUT /api/fixtures/cases/{slug}` by default. The [Codespaces startup script](../.devcontainer/preview.sh) enables it automatically. To enable saving, start the backend with the following command.

```sh
TSUMEGO_ALLOW_FIXTURE_WRITE=1 cargo run --release -p tsumego_web
```

In PowerShell, set `$env:TSUMEGO_ALLOW_FIXTURE_WRITE=1` before starting the server. Use lowercase ASCII letters, digits and underscores for the slug. Saving writes `problem.sgf` and `case.toml` under `fixtures/sgf/cases/<slug>/`. Reopen the case from the list or [solve the SGF with the CLI](../README.md#solve-an-sgf-from-the-command-line).

### Serve the UI and API together

Run `npm ci` and `npm run build` in `web/local/`, then run `cargo run --release -p tsumego_web` from the repository root. Axum serves `web/local/dist` and the API at <http://127.0.0.1:3000>.

### Codespaces

Create a Codespace from [main](https://github.com/gasin/golver/tree/main) via **Code → Codespaces**. The first setup builds the server. It starts on creation and resume. If the preview does not open automatically, open port 3000 from **Ports**. Keep visibility **Private** and use the same GitHub account on mobile. Open **エディタ** to register and solve problems. Saved SGFs live in the Codespace working tree.

The forwarded URL works while the Codespace runs. [Resume a Codespace](https://github.com/codespaces) or use **Rebuild Container** in VS Code to apply configuration changes. See [port forwarding](https://docs.github.com/en/codespaces/developing-in-a-codespace/forwarding-ports-in-your-codespace).

## Cloudflare Pages

Merging to `main` and publishing the site are separate steps. The production branch is `release/web`.

### Initial setup

Connect `gasin/golver` under **Workers & Pages → Pages → Connect GitHub**. Grant the GitHub App access to this repository. For a fork, substitute your own repository and production branch.

| Setting | Value |
| --- | --- |
| Production branch | `release/web` |
| Framework preset | None |
| Root directory | Leave blank for the repository root |
| Build command | `bash web/build-cloudflare-pages.sh` |
| Build output directory | `web/dist-static` |
| Build system | Version 3 |
| Environment variable | `SKIP_DEPENDENCY_INSTALL=1` |

The script installs Rust and wasm-bindgen and uses Node.js and Python from the build image. For production-only deployments, enable automatic production deployments and set preview branches to **None** under **Settings → Build → Branch control**. Verify the Pages URL before connecting a custom domain.

The draft build puts the JS modules and Wasm together under `/v3/`. Reload tabs left open
across the upgrade before starting another problem.

### Release

For a production release, record the last working Pages deployment and choose a commit on `main` that passed **Solver checks**. Fast-forward `release/web` to that commit, substituting its SHA below.

```sh
git fetch origin
git push origin <verified-commit-sha>:refs/heads/release/web
```

Confirm the new commit SHA in Pages and run the [v3 deployment checks](../docs/V3_MIGRATION.md#deployment-checks). If checks fail, restore the last working deployment in Pages. A rollback leaves Git refs unchanged. Reconcile `release/web` with a reviewed fix before the next deployment.

[Git integration](https://developers.cloudflare.com/pages/get-started/git-integration/) · [Branch controls](https://developers.cloudflare.com/pages/configuration/branch-build-controls/) · [Custom domains](https://developers.cloudflare.com/pages/configuration/custom-domains/)
