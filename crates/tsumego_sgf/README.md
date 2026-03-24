# tsumego_sgf

SGF（**ルートノード最小実装**）から [`tsumego_core::Problem`](../tsumego_core/src/problem.rs) への読み込み。

## API（概要）

| 関数 | 役割 |
|------|------|
| [`load_problem`](src/lib.rs) | ファイルパスから文字列読み込み → `Problem` |
| [`parse_sgf_to_problem`](src/lib.rs) | SGF 文字列 → `Problem`（ルートノードのみ） |

対応プロパティ・制限はリポジトリルートの [`README.md`](../../README.md) を参照。

## エラー

| 型 | 内容 |
|----|------|
| [`SgfError`](src/error.rs) | 構文・I/O（`Parse` / `Io`）。[`stable_tag`](src/error.rs): `SgfParse` / `Io` |
| [`LoadProblemError`](src/error.rs) | `SgfError` または [`ValidationError`](../tsumego_core/src/validation_error.rs)。[`stable_tag`](src/error.rs) は内側に委譲（`case.toml` の `[expect].load` 用） |

## テストデータ

共有ゴールデンは **`fixtures/sgf/cases/<slug>/`**（`case.toml` + `problem.sgf`、読み込みは [`load_sgf_fixture_cases`](src/fixture_cases.rs)）。

- 本クレートの [`tests/fixtures.rs`](tests/fixtures.rs) は **`[expect].load`** のみ検証（`load_problem` の責務範囲）。
- **`[expect].validate`** は [`tsumego_integration`](../tsumego_integration) の [`tests/sgf_acceptance.rs`](../tsumego_integration/tests/sgf_acceptance.rs) で検証。

設計上の位置づけは **[`docs/DESIGN.md`](../../docs/DESIGN.md)**。
