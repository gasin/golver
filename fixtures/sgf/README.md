# SGF フィクスチャ

ゴールデンは **`cases/<slug>/`** に集約する（`case.toml` + `problem.sgf` の同居）。スキーマは [`cases/README.md`](cases/README.md) を参照。

## ディレクトリ

| パス | 内容 |
|------|------|
| **`cases/`** | 回帰テスト・Web 一覧のソース（1 ケース = `case.toml` + `problem.sgf`） |

## `case.toml` の `[expect]`

- **`load` / `validate` の期待文字列**は、それぞれ [`LoadProblemError::stable_tag`](../../crates/tsumego_sgf/src/error.rs) / [`ValidationError::stable_tag`](../../crates/tsumego_core/src/validation_error.rs) と一致させる。成功時は **`ok`**。
- **`life`**: 死活の期待（**`Alive`** / **`Dead`** / **`Unsettled`** / **`Ko`** / **`-`**）。

意味の詳細は **[DESIGN.md](../../docs/DESIGN.md)**（§5.2 死活）を参照。

- **`[expect].load`**: `cargo test -p tsumego_sgf` の `tests/fixtures.rs`
- **`[expect].validate`**: `cargo test -p tsumego_integration` の `tests/sgf_acceptance.rs`（`life` は現状未照合）

## ツール

- **テスト**: `cargo test -p tsumego_sgf`（`load`）と `cargo test -p tsumego_integration`（`validate`）
- **Web**: `tsumego_web` は `fixtures/sgf/` をルートに `cases/` を走査
