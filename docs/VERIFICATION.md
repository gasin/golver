# ソルバの検証と計測

現行仕様の比較は `cargo build --release --locked -p tsumego_cli` と `bash web/build-static-preview.sh target/release/tsumego_cli` で行う。現行ソルバと互換エンジンはそれぞれの入力と期待値で検証する。

## テスト

リポジトリのルートで実行する。Rust と Lean のバージョンはそれぞれ `rust-toolchain.toml` と `lean-toolchain` で固定する。

```sh
rustup toolchain install
cargo test --workspace --release --locked
elan toolchain install "$(cat lean-toolchain)"
bash scripts/check-lean.sh
python3 -m unittest discover -s scripts -p 'test_*.py'
```

| 検証 | 確認すること |
| --- | --- |
| Lean の現行モデル | 盤面集合・盤上着手関数・盤面終端を入力として、永久待ちと攻めの仕掛け義務を含む探索の停止、攻守の最善値の一意性、正解初手の完全性を証明する。候補の列挙順による値と正解初手の集合の不変性も示す。 [証明の範囲](GAME_MODEL.md#停止性結果正解初手) |
| Lean と Rust の共通遷移図 | 同じ遷移図・履歴を期待値と照合する。Lean で隅の曲がり四目の両手番と全合法初手まで調べるには `bash scripts/check-lean.sh --slow` を使う。Rust は通常テストで照合する。 [フィクスチャ](../fixtures/game_model/README.md) |
| Rust の全探索との比較 | 盤面2個・着手点1個の抽象遷移図で、標準規則192条件、初回再訪と旧無限パス規則を各972条件で比較する。参照実装は合法手と遷移を共有し、再訪・裁定・資源の消費列を独立に計算する。値・手順・終端理由を照合する。 [比較テスト](../crates/tsumego_core/src/solver/game_model/exhaustive_tests.rs) |
| Rust の SGF 統合テスト | 入力、判定、コウの資源差と消費順、手順再生、予算切れ、`XQ` を省いた互換経路を確認する。 [期待値](../fixtures/sgf/README.md) |
| 静的プレビューの Wasm | 公開例題の判定と手順の再生を検査する。ネイティブ計測と比較する場合は、判定、コウ値、手順、終端理由、再訪先、無限パス区間、評価数の内訳を照合する。 |

有限資源や再訪後も対局を続ける別規則の定理と回帰テストは、ゲームモデルの検討履歴に記載する。Rust の盤面判定や探索最適化と Lean のモデルの同値性は未証明。 [別規則の検証](GAME_MODEL.md#循環と資源の検討履歴) · [有限資源の回帰テスト](../lean/GuardedFixtureChecks.lean)

GitHub Actions は push とプルリクエストで通常テスト、Wasm との照合、公開フィクスチャのネイティブ計測を行い、TSV を `search-benchmark-<SHA>` に保存する。「Solver checks」を手動実行すると Lean の全件も照合する。 [CI の設定](../.github/workflows/checks.yml)

## 性能を測る

### 現行仕様のCNN

CNNは即座に有利な終端に届く手、以前の探索で有力だった手、対象を減らす手の後で、同じ優先度の盤上着手を並べ替える。候補手が既定の4手以上残ると推論する。候補手の合法性、局面評価、枝刈りの条件、同値の最善手順を選ぶ規則には従来の処理を使う。

学習データは、同じ探索窓で枝刈りを確定できた手と、その前に試して枝刈りできなかった手のペア。入力は候補手を中心とした5×5の攻守の石・着手領域・対象・コウ禁・盤内のマスクと、手番・資源の有効状態。原典の問題群ごとに学習用・調整用・評価用を分ける。学習にはNumPyを使う。

```sh
cargo build --release --locked -p tsumego_cli
python3 scripts/collect-spec-cnn.py "$GOTOOLS_DATA_DIR/prepared" "$CNN_DATA_DIR" \
  --solver target/release/tsumego_cli
OPENBLAS_NUM_THREADS=1 python3 scripts/train-spec-cnn.py "$CNN_DATA_DIR"
target/release/tsumego_cli solve --sgf fixtures/benchmarks/6x6_life.sgf \
  --model "$CNN_DATA_DIR/gotools-spec-order.cnn" --cnn-min-candidates 4 \
  --show-trace --stats
```

収集結果と重みはGit管理外の所有者専用ディレクトリに保存する。性能比較は同じコマンドから `--model` と `--cnn-min-candidates` を外して行う。`--stats` は履歴を含む評価数、盤面終端判定の評価数、盤面グラフの展開数を出す。Wasmでも `solve_ranked_sgf` に重みを明示して比較できる。

公開17題を1,000万評価上限で解くと、CLIの手順つき評価は1,452万から443万に減った。全題の値、初手ごとの値、表示手順は一致した。Wasmの100万評価上限では13題から15題に増えた。別に確保したGoTools 96題では、250万評価で84題から85題に増えた。盤面グラフの展開数は着手順によって変わらない。

### 旧仕様のネイティブ計測

既定は18局面。各局面の値のみと手順つきを計測する。`--include-benchmarks` は長生などの個別計測用5局面を加え、計23局面・46行になる。着手点を SGF 座標順に揃え、既定の上限は各100万評価。絞り込みには `--sgf`（複数指定可）や `--mode value`／`--mode trace` を使う。 [個別計測用の入力](../fixtures/benchmarks/README.md)

CNN ありの公開基準値は、2026年11月28日の開発版を Rust 1.94.0 のリリースビルドで計測した23局面の結果。候補版だけを計測して比較できる。以下は6路盤3問の手順つきの比較で、基準値と同じ CNN ファイル・最小4候補・100万評価上限を使う。 [公開基準値](benchmarks/cnn-baseline.tsv)

```sh
export GOLVER_CNN_MODEL=/path/to/model.bin
printf '%s  %s\n' acd463eea754d8bd2ca62d28a8902da4cb47dcdcfb487240fb9ff9a1b85dd660 "$GOLVER_CNN_MODEL" |
  sha256sum --check - &&
cargo bench --locked -p tsumego_integration --bench sgf_search -- \
  --model "$GOLVER_CNN_MODEL" --cnn-min-candidates 4 --compare-data --runs 1 \
  --mode trace --budget 1000000 \
  --sgf fixtures/benchmarks/6x6_life.sgf fixtures/benchmarks/6x6_black_ad.sgf \
        fixtures/benchmarks/6x6_black_af_white_ae.sgf > /tmp/golver-cnn-next.tsv &&
python3 scripts/compare-search.py --subset docs/benchmarks/cnn-baseline.tsv /tmp/golver-cnn-next.tsv
```

全件比較では `--mode trace` と `--sgf` の代わりに `--include-benchmarks` を指定し、`--subset` を外す。入力やモデル、予算を変える場合は新しい基準を一度計測して保存する。

`--compare-data` は入力、コウ値、手順、終端理由と次の指標を TSV に出す。値のみと手順つきの両方が確定したときは値の一致も検査する。 [ベンチマーク実装](../crates/tsumego_integration/benches/sgf_search.rs)

| 指標 | 数えるもの |
| --- | --- |
| `visited_boards` | 根と実際に評価した子の盤面。裁定と手順復元を通算し、手番・コウ禁・履歴が違っても盤面が同じなら一つ。 |
| `cached_boards`／`cached_nonterminal_boards` | 候補生成だけで登録したものを含む盤面数と、そのうち終端盤面を除いた数。 |
| `evaluations` | 評価した着手の延べ数。通常探索と連続パス後の判定を合算する。予算切れの結果は `Unknown`。 |
| `rebased_cache_hits` | 不可逆な区切りを起点として保存した上下界で枝を省いた回数。 |
| `median_ms` | 各局面・モードで1回の準備実行後に計った時間の中央値。SGF の読込・入力検証・訪問盤面の集計は計時外。 |

比較ツールは入力と上限を照合した上で、判定・コウの消費順・無限区間などの変化を確認する。新しく解けた行を `newly_solved`、確定値や手順の変更を `changed`、解けなくなった行を `lost` と表示する。`changed` または `lost` があれば終了コード1、入力や計測条件の不一致なら2になる。性能比較では訪問盤面数と評価数を先に確認し、時間は同じ計測環境と実行回数で比べる。基準値にある6路盤の手順つき時間は Xeon Platinum 8573C の同一論理 CPU 上で単独実行した5回の中央値。 [比較ツール](../scripts/compare-search.py) · [時間・ピークメモリの計測条件](benchmarks/search-states.md#計測単位)

ピークメモリは、`cargo bench --locked -p tsumego_integration --bench sgf_search --no-run` が出力する実行ファイルを Linux の `/usr/bin/time -v` で直接起動し、`Maximum resident set size`（KiB）を読む。測る局面、CNN 設定、値・手順のモード、予算、実行回数を揃える。

### 旧仕様のGoTools計測

配布条件を確認して公式の `ld40000.zip` を取得し、Git 管理外の専用ディレクトリに置く。以下は対象を5子以上の連に限定し、固定512局面の両手番を CNN ありで測る手順。変換は同じ入力・選定条件なら一度でよい。 [公式配布](https://lie.math.brocku.ca/GoTools/htdocs/download.html) · [利用条件](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs)

```sh
export GOTOOLS_DATA_DIR="$HOME/.local/share/gotools-private"
mkdir -p -m 700 "$GOTOOLS_DATA_DIR"
install -m 600 "$HOME/Downloads/ld40000.zip" "$GOTOOLS_DATA_DIR/ld40000.zip"
python3 scripts/gotools_prepare.py --min-target-stones 5
python3 scripts/gotools_bench.py --model "$GOLVER_CNN_MODEL" --cnn-min-candidates 4 \
  --name baseline --mode value --budget 10000 --runs 1 --sample-positions 512
```

変換では、盤の半分以上を占め盤端に接する空領域に呼吸点を持つ連を外部石とする。外壁が単色の場合に、内側の反対色の連から最大の連を選ぶ。同数なら SGF 座標順で先の石を含む連を対象にする。`XQ` は対象から外部石と外の領域を越えず到達できる交点で、捕獲後に打てる交点も含める。同じ初期配置・対象・着手範囲は一件にまとめる。原典の解答は読み取らず、黒先と白先を一件ずつ作る。固定サンプルは原典 ID のハッシュ順で選び、`summary.json` の `input_set_sha256` で入力の一致を確認できる。 [変換と計測の仕様](../fixtures/benchmarks/README.md#thomas-wolf-の-gotools)

候補版では同じ条件で `--name candidate` として計測し、`python3 scripts/compare-search.py "$GOTOOLS_DATA_DIR/runs/baseline/details.tsv" "$GOTOOLS_DATA_DIR/runs/candidate/details.tsv"` で比較する。モデルの SHA-256 と最小候補数も照合する。先頭からケース数を絞る場合は `--sample-positions` の代わりに `--max-cases` を使う。

配布ファイル、変換した SGF、個別結果を含む `details.tsv` は Git 管理外に置く。スクリプトは作業ツリー内の出力先を拒否し、生成 SGF に `gotools-` を付ける。除外設定、フック、CI でも混入を検査する。フックの新規設定は以下のとおり。既存フックがあれば対応する検査を組み込む。 [除外設定](../.gitignore) · [pre-commit](../.githooks/pre-commit) · [pre-push](../.githooks/pre-push)

```sh
for hook in pre-commit pre-push; do
  ln -s "$(git rev-parse --show-toplevel)/.githooks/$hook" "$(git rev-parse --git-path "hooks/$hook")"
done
```

### Wasm

仕様書の14例と6路盤3題をリリース版の CLI と Wasm で評価する。全合法初手の値、コウの四成分、最善手順、資源を無効にした手数を照合する。ブラウザでの探索は100万評価、例題照合は1,000万評価を上限とする。 無条件生の確認では、合法に取れる連を一つずつ除く判定を使う。小盤面で攻めの全合法着手を列挙する判定と照合する。

```sh
cargo build --release --locked -p tsumego_cli
bash web/build-static-preview.sh target/release/tsumego_cli
node web/bench-static-fixtures.mjs 5
```

ビルドには Rust の `wasm32-unknown-unknown` ターゲット、`wasm-bindgen` CLI 0.2.108、Node.js 22 が必要。出力は `web/dist-static/`。仕様例題は [tsumego-spec の例題](https://github.com/gasin/tsumego-spec/tree/1c8a73a1396550d0872d043212b330541d6b29ed/fixtures/board) に基づく。
