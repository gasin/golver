# 着手順CNN

`spatial-pair-v3.cnn` は、盤面上の位置を保って候補手を並べるCNNの重み。CLIとブラウザ版の通常探索に同梱する。着手の優先順位を付けるために使う。モデルの出力は盤面の判定値に使わない。

このCNNは、Thomas Wolf の GoTools 詰碁データベースの局面4,488題を用い、golver の探索で得た候補手の優劣を教師として学習した。 [GoToolsの配布元・利用条件](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs) · [学習手順](../docs/VERIFICATION.md#現行仕様のcnn)

配布ファイルは形式を識別するヘッダと1,520個の32ビット浮動小数点パラメータで構成する。

```sh
cargo run --release --locked -p tsumego_cli -- solve \
  --sgf fixtures/benchmarks/spec-v1/6x6_black_ae.sgf \
  --model models/spatial-pair-v3.cnn
```
