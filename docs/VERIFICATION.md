# ソルバの検証と計測

## テスト

```sh
cargo test --workspace --release --locked
python3 -m unittest discover -s scripts -t . -p 'test_*.py'
cargo build --release --locked -p tsumego_cli
bash web/build-static-preview.sh target/release/tsumego_cli
```

静的版のビルドで、公開22例の3モードを既知の値と照合する。ネイティブ CLI を渡すと、初手別の値と手順も Wasm と比較する。ビルド後の `node web/bench-static-fixtures.mjs 5` は、Wasm の全初手計算を計時する。 [Webのビルド要件](../web/README.md)

現行仕様の形式化と証明の範囲は [tsumego-spec](https://gasin.github.io/tsumego-spec/introduction.html) を参照。

## 候補制限・早期終端の変更時

[規則別の証明状況](SEARCH_RULES.md#規則別の証明状況) に ID、適用条件、依存する規則、保存する値、証明状況を記録する。証明済みとする場合は、対象の履歴と出力範囲を明記して証明にリンクする。テストだけで証明済みにはしない。

比較時は盤面と初手番、試し打ちの全手順、適用規則、計算上限を揃え、変更対象だけを切り替える。問題全体と、パスを含む各合法初手の値を別々に照合する。早期終端で列挙が止まった場合、値の不一致、未確定は区別する。反例には再現手順と破れた条件を添える。

K2・K3 の[仮編入テスト](../crates/tsumego_core/src/solver/spec_engine/closed_dame.rs)では、同じ段と異なる段で接続点を重複して使えないことを確認する。二連が同じ連を経由する形と三段の形では、パスを含む守りの全応手に対し、攻めが予約した点でつなぐ手順を実際に打つ。対象の捕獲か、実際の外壁での眼候補不足までを検査する。接続開始前の再訪履歴は含めない。

K4 は `cargo test --release --locked -p tsumego_core --lib suicide_bridge -- --nocapture` で検査する。一連と二連の接続が競合する場合は二連を優先し、守りの全応手に対して一手で両方をつなげることを確認する。守りが接続点で石を取れる形や、予備の呼吸点が重複する形は除く。

さらに右と下を攻めの外壁で囲んだ 3×3・4×3 の隅で、各点を空点・攻め石・守り石とした全配置を生成する。合法な配置の各守りの連を一つずつ対象とし、死にと判定したうち、K4 の予約が可能なもの、K1 で別連を仮想的に対象連に含めたもの、形の判定で外側に取れる攻め石を含むものを検査する。各点を一つずつ空けて周囲を対象連から埋められるか調べ、眼候補から到達できる呼吸点と、領域ごとに求めた比較対象が一致することを確認する。着手生成側の対象駄目が比較から外れること、統合する連が各守りの連を個別に調べた結果と一致することも確認する。

- 両手番で、パスを含む守りの全合法応手に対して実際に対象を捕獲できるかを調べる。早期終端・候補の枝刈り・終端証明の表は使わない。
- まず X2 と同じ検査で、守りにコウの即時取り返しを無制限に許す。攻めはパスせず、対象以外を取れるのは自分の連につながる手で一回までとする。
- そこで捕獲を示せない場合は、初期コウ禁・既出局面が空の状態から、三つの資源段階それぞれで再訪規則を適用して読む。コウ材が有効な間は攻めを対象捕獲・実際の外壁に接する着手・パスに限る。循環裁定では成功とせず、26手以内の捕獲を求める。手数の上限はこの検査だけに使う。

L2 は `cargo test --release --locked -p tsumego_core --lib live_pocket -- --nocapture` で検査する。六点以下の連結形を中央・辺・隅に置き、一つの連で囲める合法配置について、実際の着手と捕獲で二眼を守れるかを調べる。表引き、死に形の判定との重複、攻め石が対象連に接しない場合の除外を確認する。五点の例では、守りから内側を詰めると負ける場合も、待ってから両方の攻めに応じられることを確認する。外部の手順や任意の履歴はこの検査の対象に含めない。

X2 は `cargo test --release --locked -p tsumego_core --lib pocket_oracle -- --nocapture` で全307形について、中央で駄目あり・なしの両方を通る配置と表引きの一致を調べる。別途、全方向の中央・辺・隅で外の駄目を0〜2点とし、両手番から早期終端を使わず通常の着手処理で捕獲を検査する。守りにはパスを含む全応手を許す。攻めはパスせず、対象連以外の捕獲は自分の連につながる手で一度だけ許す。この捕獲検査は外の駄目が単純な形に限る。外側でコウが起こり得る欠け目には、この検査だけでは捕獲を示せない場合がある。

`x2_bent_four` は隅の四点・五点の L 字を回転・反転し、空点を一つ以上含む全配置から A・B・B′ だけが選ばれることを調べる。三形について両手番・三つの資源段階で、早期終端・候補制限・証明表を使わず、守りの全合法応手に対して32手以内の実際の捕獲を確認する。コウ材の有効中は攻めをパスと対象捕獲に限る。32手はこの検査の上限で、ソルバには適用しない。直前の攻めのパスに守りがパスを返して生きる場合も検査する。

`x2_uses_the_same_exterior_eye_test_as_smaller_pockets` は同じ内部四目を使い、外側の欠け目を埋めずに別連につなげるかで、眼候補と死に判定が切り替わることを確認する。外側に取れる攻め石を置いた場合も、捕獲後にその点が眼候補になる形とならない形を区別する。履歴やコウ禁を含む全局面の証明ではない。

## 全初手の検証

値のみ・代表手順・全初手・ブラウザの分割計算で [df-pn](SPEC_SEARCH.md#証明数探索) を使う。各合法手を固定して履歴を引き継いだ値のみの探索と、コウの四成分まで照合する。予算切れのときは通知済みの各手が完走時と一致し、重複しないことを確認する。

静的版のビルドでは本コウの初期局面とパス・取り返しを含む試し打ち後の局面でメモリ停止を模擬する。初手ごと、応手ごとの両方に分割し、各枝を Wasm で評価して共有探索と照合する。

枝の再開だけでは評価回数が増えないため、時間・展開局面数・登録盤面数も併記する。Wasm は同じメモリ上限で、最初の通知までの時間、完了時間、線形メモリ量を分けて測る。

## ネイティブ

公開固定セットは [spec-v1.json](../fixtures/benchmarks/spec-v1.json)。リリース版の CLI をビルドし、値のみ・代表手順・全初手を各1,000万評価の上限で測る。各測定は準備実行1回と計時3回。候補の計測値を別ファイルに保存し、保存済みの基準値と比較する。

```sh
cargo build --release --locked -p tsumego_cli
python3 -m scripts.benchmarks.spec_benchmark run --output /tmp/golver-candidate.json
python3 -m scripts.benchmarks.spec_benchmark compare docs/benchmarks/spec-v1-three-modes.json /tmp/golver-candidate.json
```

ケース別の計測差も見る場合は、比較コマンドに `--details` を付ける。従来の CNN 無効のスナップショットとの比較には、計測時に `run --no-cnn` を指定する。

計測の `--mode` は `value`（値のみ）、`value-line`（代表手順）、`initial-values`（初手別の値）から選ぶ。既定の `all` は CI と同じ3種類を計測する。幅優先で展開する場合は `--mode value --breadth-first` を指定する。 [探索モードの詳細](SPEC_SEARCH.md#探索の入口)

| 指標 | 数えるもの |
| --- | --- |
| `rule_states` | df-pn で履歴つきの状態を検査した回数。根の値の探索、手順の確定、初手の評価を含む。有限証明では、指定した手数以内での証明可否を、既知の証明や上下界から確定できず新たに検査した回数。 |
| `attack_states` | 盤面終端の判定で、攻めだけの仮想手順を検査した回数。 |
| `board_states` | 共用グラフで展開した局面数。盤面・手番・コウ禁・残存対象の組を数える。 |
| `evaluations` | 上記3項目の合計。 |
| `generated_moves` | 着手生成器が実際に生成した合法候補の累計。パスや、探索の打ち切り前に作ってから捨てた候補、同じ局面での再生成を含む。保存済みの遷移を読むだけなら増えない。 |
| `board_layouts` | 総盤面数。グラフに新規登録した石配置と残存対象の組を1盤面と数える。手番・コウ禁・履歴・資源状態の違いでは増えない。展開前に登録した盤面も含む。グラフを使わない経路では登録数は0。 |
| `median_ms` | 1局面・1モードのソルバ呼出時間の中央値。SGF とモデルの読込、盤面の組み立て、結果の文字列化は計時外。 |
| `peak_rss_kib` | Linux で、各題の計時に使ったソルバプロセスの最大常駐メモリ（`VmHWM`）。セット全体の最大値も保存する。 |

探索のみを変えるときは、入力集合の SHA-256、仕様のコミット、評価上限、CNN 設定をそろえる。特にコウは四成分を有理数のまま比較する。比較コマンドが報告する内容は次のとおり。

- 確定済みの評価値や初手別の値が変わった場合と、確定済みの値・全手順を得られなくなった場合は終了コード1。代表手順、資源無効化の位置、終端理由の変更は別に表示する。
- 予算・入力集合・計測モード・CNN 設定の不一致は終了コード2。時間とメモリは同一環境、同一の実行回数で比較する。
- 仕様変更時は `run --spec-revision <仕様のコミット>` で記録する。前版と同じ入力で比較して意味上の変更を確認し、新しい基準を仕様のコミットとともに保存する。入力を変更する場合はスイートを版上げする。

時間と最大RSSは、前後とも要求した出力が揃った問題、前後とも値が未確定の問題、前後とも値は確定したが手順または初手の値が揃わなかった問題に分けて比較する。結果が変わった問題は確定数とケース別の変化に現れる。旧スナップショットにケース別RSSがない場合は、セット全体のRSSを参照する。

CI は公開セットを1回計時し、比較結果とコミット別の JSON を残す。 [基準値](benchmarks/README.md) · [CI の設定](../.github/workflows/checks.yml)

探索の改善では、`board_states` の差から展開範囲を、展開数が近いときの `rule_states` の差から再評価や有限証明の負荷を確認する。候補生成は `generated_moves`、盤面テーブルの規模は `board_layouts` で確認する。集計では問題ごとの件数を足す。旧記録で未収録の指標は比較時に未計測として表示する。カウンタが一致して時間に差がある場合は、照合・割り当てなど1回あたりの処理を計測する。

### 現行仕様のCNN

df-pn では、CLIとWasmの両方がGoTools学習済みの位置保持・ペア教師版を使う。通常の盤上候補が4手以上ある場合に着手順を付ける。`--no-cnn` で無効化し、`--model <重みファイル>` で差し替える。起動する候補手の数は `--cnn-min-candidates` で指定する。ベンチマークのスナップショットには重みの SHA-256 と起動条件を記録する。

従来の通常探索用モデル `crates/tsumego_core/src/solver/spec_engine/bundled-order.cnn` は、合成局面3,072件の訓練用と512件の検証用から、同じ探索窓での枝刈り成功手と失敗手を収集して NumPy で学習した。現在の CLI で再学習すると、df-pn の同一比較で採否が決まった手から教師を作る。実行には `OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_bundled_cnn --solver target/release/tsumego_cli --output /tmp/golver-bundled-order.cnn` を使う。

`solve --finite-proof` は、盤面終端への有限手数の勝ちを探す値のみの実験モードとなる。同梱の証明コスト用 CNN を展開中に使う。コウや、予算内に有限証明が見つからなかった局面は `Unknown` となる。計測スクリプトでは `run --finite-proof --mode value` を指定する。このモードで CLI の `--collect-cnn` を指定すると、盤上の候補手ごとに空のキャッシュから基準探索を行い、確定した証明の評価数で比較ペアを出力する。予算切れの候補は比較から省く。

`solve --shared-proof` は有限証明と幅優先の展開を交互に行い、同じグラフでコウや再訪も評価する値のみの実験モード。計測では `run --shared-proof --mode value` と指定する。`--model` は有限証明の着手順の重みを差し替える。履歴つきの比較探索には df-pn の同梱モデルを使う。

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_bundled_cnn --solver target/release/tsumego_cli --proof-cost --budget 4096 --output /tmp/golver-bundled-proof-cost.cnn
```

GoTools を用いたローカル学習では、収集結果と重みを Git 管理外の所有者専用ディレクトリに保存する。

CLI は実行ディレクトリに `gotools-default-order.cnn` があればそれを優先する。`--bundled-cnn` は同梱の位置保持・ペア教師版を使い、`--model` は指定したファイルを使う。ベンチマークスクリプトは計測する重みのハッシュを記録する。従来の基準と重みをそろえて計測するときは `--model crates/tsumego_core/src/solver/spec_engine/bundled-order.cnn` を指定する。 [重みと学習元](../models/README.md)

```sh
python3 -m scripts.training.collect_spec_cnn "$GOTOOLS_DATA_DIR/prepared" "$CNN_DATA_DIR" \
  --solver target/release/tsumego_cli
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_spec_cnn "$CNN_DATA_DIR"
```

盤面全体を使うモデルの実験では、次の手順で学習用と検証用の比較を収集する。分割は両手番と回転・反転で一致する問題をまとめて先に固定する。収集では、探索中に値の差が証明できた比較と、同じ比較条件・履歴から候補を独立に読んだ比較を使う。`--split test` は設定を選んだ後の比較用とする。

```sh
python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$BOARD_CNN_DIR" plan
for split in train dev; do
  python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$BOARD_CNN_DIR" \
    collect --split "$split" --solver target/release/tsumego_cli
done
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_board_order "$BOARD_CNN_DIR" --name full
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$BOARD_CNN_DIR/gotools-board-full.cnn" --move-budget 1000000
```

同じ教師データで5×5の近傍だけを使う対照モデルは `--local-only` で学習できる。モデルが並べた通常候補に対する手作業の補正を外した比較には、CLI の `--cnn-raw-order` を使う。

各着手の結果と証明局面数を教師にする場合は、上の `plan` で固定した分割を使い、`collect --move-targets --split train` と `collect --move-targets --split dev` で収集する。学習は `OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_move_targets "$BOARD_CNN_DIR"`。位置を保つ版の重みを出力する。従来の比較ペアで同じ推論構成を試す場合は、`python3 -m scripts.training.train_board_order --spatial` を使う。

採点対象は、候補手を打った後の正確な値と、元の局面の最良値。守りが生き、または攻めが死にを取れる手には、最小証明木の局面数も付ける。勝つ側の手番では証明できる子の最小、相手の手番では全ての子の合計に、現在の局面1つを加える。盤面終端と再訪裁定は葉として数える。同じ局面が別の枝に現れれば別々に数える。証明木の最小性を検査する作業上限に達した場合は、値だけを使う。

学習目標は、最良値を達成する手に1、それ以外に0を与え、証明局面数 $N$ が分かるときは $1/(2(1+\log_2 N))$ を加える。証明局面数のない手は、対応する0.5幅の区間に入る予測を許す。

#### 着手後の値を数値教師にする

着手後の値だけを教師にする場合は、同じ分割に対して次の収集・変換を行う。各着手の前後の盤面、手番・資源状態、コウ禁、コウ材付き着手かどうか、着手後の正確な値を保存する。元の局面の最良値や証明木の大きさを計測する工程は省く。上限内で着手後の値が確定した行を保存する。

```sh
for split in train dev test; do
  python3 -m scripts.training.collect_board_order "$GOTOOLS_DATA_DIR/prepared" "$MOVE_VALUES_DIR" \
    collect --move-values --split "$split" --solver target/release/tsumego_cli --budget 50000
done
python3 -m scripts.training.encode_move_values "$MOVE_VALUES_DIR"
```

`$MOVE_VALUES_DIR` には、事前に `plan` で作った分割を置く。出力は `scalar/` 内の圧縮TSVと `value-map.json`。TSVの最終列が守り側から見た数値で、死にを0、生きを1とする。コウは学習用に現れた4成分の辞書式順序を使ってその間に置く。正負を対称に扱い、`Ko(0,0,0,0)` は0.5になる。学習用の基準点の間に初めて現れた値には、その区間の中点を割り当てる。スコアは順序を表し、元のコウ値も別列に保存する。守りはスコアが大きい手、攻めは小さい手を優先する。

着手後の数値だけで位置を保つCNNを学習する。着手前の盤面を入力し、守りの手には教師の値 $v$、攻めの手には $1-v$ を与える。学習時はシグモイドを通したスコアを数値教師と比較し、推論時はシグモイドの前のスコアが高い順で読む。検証損失が最小の時点の重みを保存する。

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_move_values "$MOVE_VALUES_DIR" \
  --name value4488 --epochs 60 --report-test
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$MOVE_VALUES_DIR/gotools-board-value4488.cnn"
```

#### 3×3の残差ブロックと生き・死にの誤差

位置保持CNNの8チャネルに、3×3畳み込み2層の残差ブロックを加える。中間層は4チャネル。学習時は候補手の周りの9×9と盤面全体から計算した方向別の特徴を使う。これは盤面全体を畳み込んだときの、その候補手の計算に相当する。

生き・死にを教師とする手の交差エントロピーに $1+4(p-y)^2$ を掛ける。$p$ は手番側から見た予測値、$y$ は教師値。反対の結果を強く予測すると倍率は最大5に近づく。コウの教師には通常の交差エントロピーを使う。

PyTorchを使い、既存の数値教師版を共通の初期値として、残差ブロックとペナルティの有無4通りを学習する。検証データの通常の交差エントロピーで各版の保存時点を選ぶ。下記の入出力はGoTools用の所有者専用ディレクトリに置く。

```sh
OPENBLAS_NUM_THREADS=1 python3 -m scripts.training.train_residual_move_values \
  "$MOVE_VALUES_DIR" "$RESIDUAL_RUN_DIR" "$MOVE_VALUES_DIR/gotools-board-value4488.cnn"
target/release/tsumego_cli solve --sgf "$PROBLEM_SGF" --stats \
  --model "$RESIDUAL_RUN_DIR/gotools-board-residualterminal.cnn"
```

### GoTools のローカル計測

公式の ZIP を Git 管理外の所有者専用ディレクトリに置く。高予算の比較では `--gotools-suite` に、事前に固定したケース ID と SGF の SHA-256 の一覧を指定する。省略時は対象連が5子以上の固定512局面を両手番で測る。盤面サイズ上限の対象外は `Unsupported`、評価上限で値が確定しなかった場合は `Unknown` と記録する。 [選定と利用条件](../fixtures/benchmarks/README.md#gotools)

```sh
# 変換済みなら最初のコマンドは省略できる。
python3 -m scripts.benchmarks.gotools_prepare --min-target-stones 5
python3 -m scripts.benchmarks.spec_benchmark run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/runs/gotools-hard-v1-1m.json" \
  --mode value --budget 1000000 --runs 1 --output "$GOTOOLS_DATA_DIR/gotools-candidate-1m.json"
python3 -m scripts.benchmarks.spec_benchmark run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/runs/gotools-hard-v1-10m.json" \
  --mode value --budget 10000000 --runs 1 --output "$GOTOOLS_DATA_DIR/gotools-candidate-10m.json"
```

同じ `compare` で、ローカルに保存した前版と比較できる。原本、変換 SGF、個別結果、実験用モデルは Git 管理外に置く。フックは `git config core.hooksPath .githooks` で有効にする。 [混入防止](../scripts/gotools_private.py) · [公開済みCNN](../models/README.md)

従来の固定512局面を10万評価の基準と比べる場合は `--gotools-suite` を省略し、`--budget 100000` を使う。

### 全初手の速度比較（speed-v2）

標準は軽量・中量・重量を20題ずつ、各層で攻め先手・守り先手を10題ずつとする。基準版での選定時に、全初手の確定まで10〜100 ms、100 ms〜1秒、1〜10秒の範囲で区分した（下端を含む）。以後は再分類しない。別枠の `speed-v2-hard` は10秒以上、`speed-v2-unresolved` は1億評価で全初手が揃わなかった問題。旧20題は過去との比較用に残す。

各題の実行時間の中央値を取り、候補版と基準版の時間比の幾何平均を層別と全体で見る。負の変化率が短縮を表す。両版で全初手の値がコウの内訳まで一致した問題のみを集計し、完了数の増減と値の差を先に確認する。評価回数・候補生成数・登録盤面数は合計、ピーク RSS は最大値。打ち切りを時間やメモリの改善に含めない。

問題・選定表・基準結果は Git 外の専用ディレクトリに置く。比較には同じ入力と論理 CPU を使う。各回とも新規プロセスで、追加の準備実行は行わない。別枠も同じ手順で `suite` を切り替える。結果名は実行ごとに変える。

```sh
suite=speed-v2
dir="$GOTOOLS_DATA_DIR/benchmarks/speed-v2"
out="$GOTOOLS_DATA_DIR/runs/gotools-$suite-$(date +%Y%m%d-%H%M%S).json"
taskset -c "${BENCH_CPU:-4}" python3 -m scripts.benchmarks.spec_benchmark run \
  --gotools "$GOTOOLS_DATA_DIR" --gotools-suite "$dir/gotools-$suite.json" \
  --mode initial-values --budget 100000000 --runs 2 --output "$out"
python3 -m scripts.benchmarks.spec_benchmark compare "$dir/gotools-$suite-baseline-3316bf0.json" "$out" --details
```

旧20題での回帰検査は以下のとおり。

```sh
taskset -c "${BENCH_CPU:-4}" python3 -m scripts.benchmarks.spec_benchmark run --gotools "$GOTOOLS_DATA_DIR" \
  --gotools-suite "$GOTOOLS_DATA_DIR/benchmarks/speed-v1/gotools-speed-v1.json" \
  --mode initial-values --budget 100000000 --runs 1 \
  --output "$GOTOOLS_DATA_DIR/runs/gotools-speed20-candidate.json"
python3 -m scripts.benchmarks.spec_benchmark compare \
  "$GOTOOLS_DATA_DIR/runs/gotools-speed20-baseline-4cb09c0.json" \
  "$GOTOOLS_DATA_DIR/runs/gotools-speed20-candidate.json"
```
