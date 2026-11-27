# フィクスチャ（リポジトリ共通）

ワークスペース全体で共有するテストデータ・ゴールデンファイル置き場です。  
クレート固有の小さなユニットテスト用データは、各 `crates/*/tests/` に置いても構いません。

## フィクスチャの使い分け

| パス | 用途 |
|------|------|
| [`sgf/`](sgf/README.md) | 実盤面の読み込み、盤上着手、指定手順からの判定を検証する。ケースごとに `case.toml` と `problem.sgf` を置く。 |
| [`game_model/`](game_model/README.md) | 履歴やパスの分岐を小さな遷移図で指定し、Rust と Lean を同じ期待値で検証する。 |
| [`benchmarks/`](benchmarks/README.md) | 4路盤と6路盤の個別計測用入力。`--include-benchmarks` で SGF ケースとまとめて測定できる。 |

## SGF サブツリー（`fixtures/sgf/`）

- **`cases/<slug>/`** — `case.toml`（期待値）と **`problem.sgf`**（盤面）を同居。`load` / `validate` / `life` の意味はケースごとに `[expect]` で区別する。

`load` のエラー期待値は `tsumego_sgf` でエラータグと照合する。`tsumego_integration` は `validate` と、指定された `life` の期待値を実際の結果と照合する。コウの資源差や消費順まで検証したい場合は `ko_rules.toml` または静的プレビューの期待値を使う。 [SGF ケースの規約](sgf/README.md)

静的プレビューとベンチマークも同じ SGF を使う。 [期待値の管理](sgf/README.md) · [検証と計測の手順](../docs/VERIFICATION.md)
