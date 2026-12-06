# ソルバの検証と計測

## テスト

```sh
cargo test --workspace --release --locked
python3 -m unittest discover -s scripts -p 'test_*.py'
cargo build --release --locked -p tsumego_cli
bash web/build-static-preview.sh target/release/tsumego_cli
```

静的版のビルドで公開例題の評価と全合法初手の値をゴールデンデータと照合し、Rust と Wasm の手順も比べる。ビルド後に `node web/bench-static-fixtures.mjs 5` で Wasm の時間を計測できる。ビルド要件は [Web の説明](../web/README.md) を参照。

現行仕様の形式化と証明の範囲は [tsumego-spec](https://gasin.github.io/tsumego-spec/introduction.html) を参照。golver 内の Lean と抽象遷移図は互換規則の回帰テストとして `bash scripts/check-lean.sh` で確認できる。`--slow` を付けると全件を照合する。 [互換規則のフィクスチャ](../fixtures/game_model/README.md)

## ネイティブ

公開固定セットは [spec-v1.json](../fixtures/benchmarks/spec-v1.json)。リリース版の CLI をビルドし、値のみと手順つきを各1,000万評価の上限で測る。各測定は準備実行1回と計時3回。候補の計測値を別ファイルに保存し、保存済みの基準値と比較する。

```sh
cargo build --release --locked -p tsumego_cli
python3 scripts/spec_benchmark.py run --output /tmp/golver-candidate.json
python3 scripts/spec_benchmark.py compare docs/benchmarks/spec-v1-board-terminals.json /tmp/golver-candidate.json
```

ケース別の計測差も見る場合は、比較コマンドに `--details` を付ける。従来の CNN 無効のスナップショットとの比較には、計測時に `run --no-cnn` を指定する。

値のみの既定は必要になった局面からの展開で、手順つきの既定は幅優先の展開。CLI の `--breadth-first` は値のみでも幅優先を使い、`--on-demand` は手順つきでも動的に展開する。計測コマンドにも同じオプションがあり、いずれも入力や評価条件を揃えて比較できる。 [探索モードの詳細](SPEC_SEARCH.md#探索の入口)

| 指標 | 数えるもの |
| --- | --- |
| `rule_states` | 通常探索で履歴つきの状態を検査した回数。根の値の探索、手順の確定、初手の評価を含む。有限証明では、指定した手数以内での証明可否を、既知の証明や上下界から確定できず新たに検査した回数。 |
| `attack_states` | 盤面終端の判定で、攻めだけの仮想手順を検査した回数。 |
| `board_states` | 共用グラフで展開した局面数。盤面・手番・コウ禁・残存対象の組を数える。 |
| `evaluations` | 上記3項目の合計。 |
| `median_ms` | 1局面・1モードのソルバ呼出時間の中央値。SGF とモデルの読込、盤面の組み立て、結果の文字列化は計時外。 |
| `peak_rss_kib` | Linux で、各題の計時に使ったソルバプロセスの最大常駐メモリ（`VmHWM`）。セット全体の最大値も保存する。 |

探索のみを変えるときは、入力集合の SHA-256、仕様のコミット、評価上限、CNN 設定をそろえる。特にコウは四成分を有理数のまま比較する。比較コマンドが報告する内容は次のとおり。

- 確定済みの評価値や初手別の値が変わった場合と、確定済みの値・全手順を得られなくなった場合は終了コード1。代表手順、資源無効化の位置、終端理由の変更は別に表示する。
- 予算・入力集合・計測モード・CNN 設定の不一致は終了コード2。時間とメモリは同一環境、同一の実行回数で比較する。
- 仕様変更時は `run --spec-revision <仕様のコミット>` で記録する。前版と同じ入力で比較して意味上の変更を確認し、新しい基準を仕様のコミットとともに保存する。入力を変更する場合はスイートを版上げする。

時間と最大RSSは、前後とも要求した出力が揃った問題、前後とも値が未確定の問題、前後とも値は確定したが手順または初手の値が揃わなかった問題に分けて比較する。結果が変わった問題は確定数とケース別の変化に現れる。旧スナップショットにケース別RSSがない場合は、セット全体のRSSを参照する。

CI は公開セットを1回計時し、比較結果とコミット別の JSON を残す。 [基準値](benchmarks/README.md) · [CI の設定](../.github/workflows/checks.yml)

探索の改善では、`board_states` の差から展開範囲を、展開数が近いときの `rule_states` の差から再評価や有限証明の負荷を確認する。カウンタが一致して時間に差がある場合は、照合・割り当てなど1回あたりの処理を計測する。

### 現行仕様のCNN

同梱の CNN は、通常の盤上候補が4手以上ある場合に着手順を付ける。CLI と Wasm は同じ重みを使う。`--no-cnn` で無効化し、`--model <重みファイル>` で差し替える。起動する候補手の数は `--cnn-min-candidates` で指定する。ベンチマークのスナップショットには重みの SHA-256 と起動条件を記録する。

同梱の重みは、合成局面3,072件の訓練用と512件の検証用から、同じ探索窓での枝刈り成功手と失敗手を収集して NumPy で学習した。合成局面だけから再学習するには `OPENBLAS_NUM_THREADS=1 python3 scripts/train-bundled-cnn.py --solver target/release/tsumego_cli --output /tmp/golver-bundled-order.cnn` を実行する。

`solve --finite-proof` は、盤面終端への有限手数の勝ちを探す値のみの実験モードとなる。同梱の証明コスト用 CNN を展開中に使う。コウや、予算内に有限証明が見つからなかった局面は `Unknown` となる。計測スクリプトでは `run --finite-proof --mode value` を指定する。このモードで CLI の `--collect-cnn` を指定すると、盤上の候補手ごとに空のキャッシュから基準探索を行い、確定した証明の評価数で比較ペアを出力する。予算切れの候補は比較から省く。

`solve --shared-proof` は有限証明と幅優先の展開を交互に行い、同じグラフでコウや再訪も評価する値のみの実験モード。計測では `run --shared-proof --mode value` と指定する。`--model` は有限証明の着手順の重みを差し替える。履歴つきの比較探索には通常探索の同梱モデルを使う。

```sh
OPENBLAS_NUM_THREADS=1 python3 scripts/train-bundled-cnn.py --solver target/release/tsumego_cli --proof-cost --budget 4096 --output /tmp/golver-bundled-proof-cost.cnn
```

GoTools を用いたローカル学習では、収集結果と重みを Git 管理外の所有者専用ディレクトリに保存する。

```sh
python3 scripts/collect-spec-cnn.py "$GOTOOLS_DATA_DIR/prepared" "$CNN_DATA_DIR" \
  --solver target/release/tsumego_cli
OPENBLAS_NUM_THREADS=1 python3 scripts/train-spec-cnn.py "$CNN_DATA_DIR"
```

### GoTools のローカル計測

公式の ZIP を Git 管理外の所有者専用ディレクトリに置く。高予算の比較では `--gotools-suite` に、事前に固定したケース ID と SGF の SHA-256 の一覧を指定する。省略時は対象連が5子以上の固定512局面を両手番で測る。盤面サイズ上限の対象外は `Unsupported`、評価上限で値が確定しなかった場合は `Unknown` と記録する。 [選定と利用条件](../fixtures/benchmarks/README.md#gotools)

```sh
# 変換済みなら最初のコマンドは省略できる。
python3 scripts/gotools_prepare.py --min-target-stones 5
python3 scripts/spec_benchmark.py run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/runs/gotools-hard-v1-1m.json" \
  --mode value --budget 1000000 --runs 1 --output "$GOTOOLS_DATA_DIR/gotools-candidate-1m.json"
python3 scripts/spec_benchmark.py run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/runs/gotools-hard-v1-10m.json" \
  --mode value --budget 10000000 --runs 1 --output "$GOTOOLS_DATA_DIR/gotools-candidate-10m.json"
```

同じ `compare` で、ローカルに保存した前版と比較できる。配布ファイル、変換 SGF、個別結果、重みは Git 管理外に置く。除外設定とフックを有効にするには `git config core.hooksPath .githooks`。 [混入防止](../scripts/gotools_private.py)

従来の固定512局面を10万評価の基準と比べる場合は `--gotools-suite` を省略し、`--budget 100000` を使う。 [上限ごとの集計](benchmarks/history.md#gotools-固定512局面)
