# フィクスチャ（リポジトリ共通）

ワークスペース全体で共有するテストデータ・ゴールデンファイル置き場です。  
クレート固有の小さなユニットテスト用データは、各 `crates/*/tests/` に置いても構いません。

## レイアウト（拡張方針）

| パス | 用途 |
|------|------|
| **`sgf/`** | SGF ケース（`cases/<slug>/case.toml` + `problem.sgf`）。数百〜数千件になっても `cases/` 下にサブディレクトリを増やす。 |
| **[`game_model/`](game_model/README.md)** | Lean と Rust の探索が同じ値を返すか確認するための遷移と期待値。 |
| （将来例）`benchmarks/` | 性能計測専用（巨大 SGF など） |
| （将来例）`regression/` | バグ再現用の最小ケース |

## SGF サブツリー（`fixtures/sgf/`）

- **`cases/<slug>/`** — `case.toml`（期待値）と **`problem.sgf`**（盤面）を同居。`load` / `validate` / `life` の意味はケースごとに `[expect]` で区別する。

`[expect].load` / `[expect].validate` のエラー期待値は、それぞれ `LoadProblemError::stable_tag` / `ValidationError::stable_tag` と一致させる（詳細は [`sgf/README.md`](sgf/README.md)）。**テストの置き場**: `load` → `tsumego_sgf`、`validate` → `tsumego_integration`（`core` は SGF 非依存）。`life` は Web 表示など用にマニフェストへ保持。

詳細は [`sgf/README.md`](sgf/README.md) を参照。
