# golver

明示した着手領域で詰碁の死活を読みます。SGF の `TR` が生存対象の代表点、`XQ` が盤上着手を許す交点です。履歴ベースのソルバは `Alive`、`Dead`、優劣付きの `Ko` を返し、探索予算切れは `Unknown` として表示します。

## 使う

- スマホやPCで盤面を編集し、判定と最善手順を確認できます。 [静的プレビュー](https://golver-sgf-preview.fuzzywhale19.chatgpt.site/) · [Web の使い方](web/README.md)
- SGF を CLI で評価するには、リポジトリのルートで次を実行します。

```sh
cargo run --release --locked -p tsumego_cli -- solve --sgf fixtures/sgf/cases/one_move_capture/problem.sgf
```

CLI と Axum 版では、`XQ` がない SGF を互換ソルバ `static_life` で扱います。

`XQ` がある SGF では、手元の CNN モデルを指定して継続手を順位付けできます。モデルを指定した探索では、着手領域と予算に応じて補助探索も試します。推論下限は既定で4候補で、`--cnn-min-candidates` で変更できます。 [探索順と予算配分](docs/SEARCH.md)

```sh
cargo run --release --locked -p tsumego_cli -- solve --sgf problem.sgf \
  --model /path/to/model.bin --cnn-min-candidates 4 --move-budget 10000000
```

公式ベンチマークの `sgf_search` でも `--model` と `--cnn-min-candidates` を使えます。学習データと重みはローカルで管理します。

## 開発する

```sh
cargo test --workspace --release --locked
bash scripts/check-lean.sh
bash web/build-static-preview.sh
node web/bench-static-fixtures.mjs 5
```

探索を改善するときは、変更前後で同じ局面を解き、コウの評価値と最善手順を照合してから訪問盤面数を比較できます。GitHub Actions の `search-benchmark-<SHA>` には、そのリビジョンのネイティブ計測結果を保存します。 [比較の手順](docs/VERIFICATION.md#ネイティブ) · [GoTools のローカル計測](docs/VERIFICATION.md#gotools-のローカル計測) · [Codex Cloud のセットアップ](docs/CLOUD_DEVELOPMENT.md)

## 設計と仕様

- [リポジトリの構成](docs/DESIGN.md)
- [死活とコウのゲームモデル](docs/GAME_MODEL.md)
- [Rust の現行探索仕様](docs/SEARCH.md)
- [探索の本線と改善の採用基準](docs/SEARCH_DESIGN.md#現在の本線)
- [フィクスチャの管理](fixtures/README.md)
