# Copilot Instructions for `golver`

## Big picture (workspace boundaries)
- Rust workspace has 5 crates: `tsumego_core`, `tsumego_sgf`, `tsumego_integration`, `tsumego_cli`, `tsumego_web` (see root `Cargo.toml`).
- Keep dependency direction one-way: `core <- sgf <- {cli, web}`; do not add SGF/IO/HTTP concerns to `tsumego_core`.
- `tsumego_core` owns domain logic: board/problem types, `validate_v1`, and solver APIs (`analyze_target_life*`).
- `tsumego_sgf` is adapter-only: SGF parsing/loading and SGF encode/decode to `Problem`.
- `tsumego_integration` is test-only (`publish = false`), validating fixture expectations across `core + sgf`.

## Data flow and contracts
- Typical path in both CLI/Web: `load_problem` -> `validate_v1` -> `analyze_target_life_with_config`.
- Error tags are contract-critical:
  - `ValidationError::stable_tag()` in `crates/tsumego_core/src/validation_error.rs`
  - `LoadProblemError::stable_tag()` / `SgfError::stable_tag()` in `crates/tsumego_sgf/src/error.rs`
- Fixture expectations in `fixtures/sgf/cases/<slug>/case.toml` must match those stable tags (`ok` on success).
- `validate_v1` is versioned by name; preserve this style for breaking validation changes (`validate_v2`, etc.).

## Fixtures and tests (project-specific)
- Fixture source of truth: `fixtures/sgf/cases/<slug>/` with `case.toml` + `problem.sgf`.
- `tsumego_sgf` tests verify `[expect].load` only; `tsumego_integration/tests/sgf_acceptance.rs` verifies `[expect].validate` and `life`.
- Prefer targeted runs first:
  - `cargo test -p tsumego_core`
  - `cargo test -p tsumego_sgf`
  - `cargo test -p tsumego_integration --test sgf_acceptance`
- Before finishing substantial changes, run `cargo test --workspace`.

## CLI / Web workflows
- CLI examples:
  - `cargo run -p tsumego_cli -- validate --sgf fixtures/sgf/cases/minimal_default/problem.sgf`
  - `cargo run -p tsumego_cli -- solve --sgf fixtures/sgf/cases/alive_two_eyes/problem.sgf`
- Web dev uses two processes:
  - backend: `cargo run -p tsumego_web` (API on `127.0.0.1:3000`)
  - frontend: `cd web && npm install && npm run dev` (Vite on `127.0.0.1:5173`, `/api` proxy)
- `tsumego_web` serves `web/dist` when present; otherwise API-only mode.
- Environment toggles used by code:
  - `TSUMEGO_ALLOW_FIXTURE_WRITE=1` enables `PUT /api/fixtures/cases/{slug}`
  - `TSUMEGO_LIFE_FULL_BOARD_MOVES=1` disables region-limited move enumeration

## Editing conventions in this repo
- Keep `tsumego_core` SGF-independent; put SGF fixture loading in `tsumego_sgf` / `tsumego_integration`.
- When adding/changing validation errors, update all of: enum variant, `stable_tag()`, and fixture expectations.
- Keep fixture paths robust to working directory by following existing `CARGO_MANIFEST_DIR`-relative path patterns.
- Follow existing status vocabulary exactly: `Alive`, `Dead`, `Unsettled`, `Ko`, and `ok` / `-` in fixture expectations.