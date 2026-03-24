# SGF フィクスチャ・ケース（1 ケース = 1 ディレクトリ）

各サブディレクトリに **`case.toml`** と **`problem.sgf`** を同居させる（推奨）。期待値は `[expect]` にまとめる。

## `case.toml` スキーマ

```toml
max_region_points = 400

[expect]
load = "ok"
validate = "ok"
life = "Dead"

note = "任意の説明"
```

- **`life`**: 死活の期待ラベル（**`Alive`** / **`Dead`** / **`Unsettled`** / **`Ko`** / **`-`**）。**`-`** はテストで照合しないことを意味する。

## `problem.sgf`

- 盤面は **必ず** このディレクトリ内の `problem.sgf` に置く（`fixtures/sgf/` からの相対パスは `cases/<slug>/problem.sgf`）。
- 共有したい場合は **内容のコピー**で別ケースを作る（例: 大盤を `max_region_points` だけ変えた2ケース）。

## 参照専用パス（任意）

どうしても共有ファイルを指したいときだけ、ルート相対の `sgf = "..."` を `case.toml` に書ける（[`tsumego_sgf::load_sgf_fixture_cases`](../../../crates/tsumego_sgf/src/fixture_cases.rs) の実装参照）。通常は不要。

`cargo test -p tsumego_sgf` / `tsumego_integration` と `tsumego_web` は本ディレクトリを走査する。
