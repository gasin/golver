# golver

明示した着手範囲で詰碁の死活を計算する。SGF の `XQ` は着手範囲、`TR` は生存対象、`PL` は初手番。`XQ` がある問題を [tsumego-spec](https://github.com/gasin/tsumego-spec) で評価し、生き・死に・コウを返す。予算切れは `Unknown` となる。

## 使う

```sh
cargo run --release --locked -p tsumego_cli -- solve --sgf fixtures/sgf/cases/one_move_capture/problem.sgf --show-trace
```

`--show-trace` で合法初手ごとの評価と最善手順を表示する。コウ値の四成分はパスの長期平均、コウ材の長期平均、パスの一次補正、コウ材の一次補正の順。明示着手範囲では、`MA` の印で石の捕獲を禁止しない。着手範囲外の空点が呼吸点として残る連は取れない。

盤面を編集し、スマホのブラウザ内で計算する静的版をビルドできる。 [Web の使い方](web/README.md)

## 開発する

現行ソルバは石・着手範囲・隣接点を保って空白を切り詰め、最大128交点を扱う。仕様例題の値と手順は Rust と Wasm で照合する。 [ビルドと検証](docs/VERIFICATION.md)

`XQ` のある問題では、リポジトリのルートで CLI を実行すると、`gotools-default-order.cnn` があれば通常探索に使う。同梱CNNは、この設定がない環境、ブラウザ版、CLIの `solve --bundled-cnn` で使う。`solve --no-cnn` で無効化でき、`solve --model <重みファイル>` で明示的に選べる。`XQ` のない問題は従来の互換解析を使う。 [学習と計測](docs/VERIFICATION.md#現行仕様のcnn)

GoToolsで学習した位置保持CNNは `solve --model models/spatial-pair-v3.cnn` で選べる。 [重みと学習元](models/README.md)

探索の改善は公開固定21題と、ローカルの GoTools 固定セットで比較する。 [現行ソルバの探索仕様](docs/SPEC_SEARCH.md) · [性能基準](docs/benchmarks/README.md) · [計測と比較の手順](docs/VERIFICATION.md#ネイティブ)
