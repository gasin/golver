# golver

明示した着手範囲で詰碁の死活を計算する。SGF の `XQ` は着手範囲、`TR` は生存対象、`PL` は初手番。`XQ` がある問題を [tsumego-spec](https://github.com/gasin/tsumego-spec) で評価し、生き・死に・コウを返す。値の確定前に探索予算を使い切ると `Unknown` を返す。

## 使う

```sh
cargo run --release --locked -p tsumego_cli -- solve --sgf fixtures/sgf/cases/one_move_capture/problem.sgf --show-value-line
```

| CLI | 出力 |
| --- | --- |
| `solve` | 局面全体の値 |
| `--show-value-line` | 最善値と、双方が最善値を保つ手順を1例 |
| `--show-initial-values` | パスを含む各合法初手の最善値 |
| `--show-trace` | 手数も最適化した手順と、各合法初手の最善値 |

コウ値の四成分はパスの長期平均、コウ材の長期平均、パスの一次補正、コウ材の一次補正の順。 [手順と探索予算](docs/SPEC_SEARCH.md#手順初手別の値探索予算)

ブラウザ版では、スマホでも盤面の編集、SGFの入出力、手順の再生ができる。 [golver 詰碁プレビュー](https://golver-sgf-preview.fuzzywhale19.chatgpt.site) · [Webの使い方](web/README.md)

## 開発する

現行ソルバは石・着手範囲・隣接点を保って空白を切り詰め、最大128交点を扱う。仕様例題の値と手順は Rust と Wasm で照合する。 [ビルドと検証](docs/VERIFICATION.md)

`XQ` のある問題の通常探索では、CLIとブラウザ版でGoTools学習済みの位置保持CNNを使う。CLIは `solve --model <重みファイル>` で差し替え、`solve --no-cnn` で無効化できる。`XQ` のない問題は従来の互換解析を使う。 [重みと学習元](models/README.md) · [学習と計測](docs/VERIFICATION.md#現行仕様のcnn)

探索の改善は公開固定21題と、ローカルの GoTools 固定セットで比較する。 [現行ソルバの探索仕様](docs/SPEC_SEARCH.md) · [性能基準](docs/benchmarks/README.md) · [計測と比較の手順](docs/VERIFICATION.md#ネイティブ)

[詰碁の自動生成と選別](docs/GENERATION.md)
