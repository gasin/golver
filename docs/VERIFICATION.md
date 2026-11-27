# ソルバのテストとベンチマーク

## テスト

リポジトリのルートで実行する。`rustup` は `rust-toolchain.toml` の Rust を、`elan` は `lean-toolchain` の Lean を使う。

```sh
rustup toolchain install
cargo test --workspace --release --locked
elan toolchain install "$(cat lean-toolchain)"
bash scripts/check-lean.sh
```

Wasm のビルドには次を追加する。Python 3.11 以降と Node.js 22.7 以降も使う。

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.108
bash web/build-static-preview.sh
```

| 検証 | 確認すること |
| --- | --- |
| Rust の全合法手探索との比較 | 盤面2個、着手点1個の抽象遷移図で、初回再訪と旧無限パス規則を各972条件、攻めに仕掛け義務を課す標準規則を192条件で全探索と照合する。参照実装は合法手と遷移を共有し、再訪の分類・永久待ちの裁定・コウの資源消費列を独立に計算する。値・手順・終端理由を比較する。 |
| Lean と Rust の共通フィクスチャ | 同じ遷移図・履歴を与え、規則ごとの期待値と照合する。Lean では定理と無限パスの実装も型検査する。 |
| 永久待ちと攻めの仕掛け義務（Lean） | 追加の1パスが通常どおり資源差と履歴に入ること、攻めの仕掛けから決める裁定、有限盤面での停止、各戦略の組の結末と最善値の一意性を検証する。 [仕様と定理](GAME_MODEL.md#永久待ちと攻めの仕掛け義務) |
| 正解初手（Lean） | 探索の値を保つ合法初手を全て返すこと、外れた合法手への反証戦略、候補の列挙順への不変性、継続木の値の証明書を検証する。 [初手と証明書の定理](../lean/WaitSolution.lean) |
| 全合法手順の結末（Lean・以前の裁定） | 履歴付き状態から選べる各手をパス・通常着手・コウ材付き着手としてたどり、有限・無限の全対局の採点の一意性と全順序を検証する。途中で再開しても点数が一致する。 [検討履歴と定理](GAME_MODEL.md#ある状態から到達する全結末の順序) |
| 再訪後の続行（Lean） | 内外の循環と、同じコアに任意の資源差で戻る反例を検証する。有限記憶と有限の順位を使う別の参照規則について、盤上の手順を取りこぼさないこと、値を求める計算の停止性、両側の戦略保証を確認する。 [参照規則](GAME_MODEL.md#再訪後も着手できる有限グラフの参照規則) |
| 履歴なしの初期評価と周回（Lean） | 各参照規則で全局面の初期評価が一意であること、自分で抜けられる損な周回の省略条件、実際に永久に周回する選択が残る場合の値を検証する。 [仕様と定理](GAME_MODEL.md#履歴なしの評価と損な周回) |
| 有限の外部資源（Lean） | 任意の初期残量での探索の停止、攻守が保証する値の一意性、有償着手の全消費順の復元を検証する。盤上の着手候補を資源残量から分離しても各初期資源の評価が一致すること、指定手順の必要コウ材数、一部の局面で全初期資源に通用する死活条件を確かめる。資源の有無による優劣の逆転と永久パスの裁定への依存には抽象局面を使う。 [定義と証明](GAME_MODEL.md#有限の外部資源を持つ対局) |
| 再訪を制限しない評価案（Lean） | コウの消費順に最大値がない例、周期の推定と実際の資源差、非周期的な対局を含む全初期局面の順位の存在・一意性を検証する。 [評価案と証明の範囲](GAME_MODEL.md#再訪を制限しない対局の評価案) |
| Rust の SGF 統合テスト | SGF の読込、入力検証、判定、コウの消費順、指定手順の再生、予算切れを確認する。`XQ` のない SGF の互換経路もここで検証する。 |
| 静的プレビューの Wasm | 公開例題では期待値と手順の盤面再生を確認する。ネイティブ計測の手順つき全局面では、計算ボタンと同じ入力で、判定・コウ値・着手列・終端理由・再訪先・無限パス区間・評価数の内訳まで照合する。画面操作はブラウザで手動確認する。 |

隅の曲がり四目では、有限資源モデルの盤面終端への強制到達も通常検証で調べる。双方のパス資源・攻めのコウ材をゼロとし、守りのコウ材がゼロの場合の手数と、1個の場合のパス・各盤上着手の行き先を照合する。 [有限資源の回帰テスト](../lean/GuardedFixtureChecks.lean)

隅の曲がり四目の抽象図は、現行規則での全幅探索に時間がかかる。Lean で黒番・白番の根と全合法初手の計8件まで調べるには `bash scripts/check-lean.sh --slow` を使う。Rust の通常テストではこの8件も毎回照合する。

GitHub Actions は push とプルリクエストで通常の Rust・Lean・Wasm 検証とネイティブ計測を行う。「Solver checks」を手動実行すると Lean も全件照合する。各実行の `search-benchmark-<SHA>` 成果物には比較用 TSV を保存する。Rust の最適化を含む探索全体と Lean モデルの同値性は未証明。 [CI の設定](../.github/workflows/checks.yml) · [SGF の期待値の置き場](../fixtures/sgf/README.md) · [共通遷移図の規約](../fixtures/game_model/README.md)

## 性能を測る

### ネイティブ

変更前にリポジトリのルートで実行する。

```sh
cargo bench --locked -p tsumego_integration --bench sgf_search -- \
  --compare-data --include-benchmarks --runs 1 > /tmp/golver-base.tsv
```

変更後も同じ入力・回数で測定する。

```sh
cargo bench --locked -p tsumego_integration --bench sgf_search -- \
  --compare-data --include-benchmarks --runs 1 > /tmp/golver-next.tsv
python3 scripts/compare-search.py /tmp/golver-base.tsv /tmp/golver-next.tsv
```

既定の対象は、読込・検証に成功する `XQ` 付き12ファイルの18初期局面。`ko_rules.toml` の手順を指定しないシナリオを加え、同じファイル内の同じ手番・対象は一度だけ測る。`--include-benchmarks` は個別計測用の4ファイルを追加する。上のコマンドは合計22局面を値のみと手順つきの両方で測る（44行）。着手点を SGF 座標順に揃え、既定の上限は各100万着手評価。 [個別計測用の入力](../fixtures/benchmarks/README.md) · [現行の6路盤3題の結果](benchmarks/search-states.md#現行の6路盤3題)

`--compare-data` は入力SGF、コウの資源差・消費順、最善手順・終了理由・再訪先・無限パス区間、訪問盤面数を TSV に追加する。値のみ・手順つきの両方が確定したときは、計測時に Rust の `Value` で両者の一致も調べる。評価数 `evaluations` は通常探索と連続パス後の判定で評価した着手の延べ数。`visited_boards` は根と実際に評価した子の盤面を、再判定・手順復元も通算して重複を除いた数。手番・コウ禁・履歴が違っても同じ石配置と固定属性なら1盤面と数える。`rebased_cache_hits` は履歴の区切りから保存した上下界で枝を省いた回数。予算を使い切った場合は `Unknown` を出力する。

`compare-search.py` は計測結果を読み込む際に、コウの差分、手順と再訪先、無限区間を構成する連続パス、評価数の整合を検査する。入力と上限が一致した行のうち、確定済みの値・手順の変化は `changed`、新しく解けた行は `newly_solved`、解けなくなった行は `lost` と表示する。コウは資源差と消費列の記録も照合する。`changed` または `lost` は終了コード1、入力や計測形式の不一致は2になる。`same` の行では訪問盤面の差 `boards_delta`、延べ評価数の差 `eval_delta`、時間を比較できる。

実行時間 `median_ms` は各局面・モードについて1回準備実行してから計った中央値。SGF 読込・入力検証・訪問盤面の集計は計時区間の外にある。時間を比較するときは同じ環境で両方の `--runs` を5などに揃える。 [過去の時間・ピークメモリの計測条件](benchmarks/search-states.md#計測単位)

特定のSGFだけを測る場合は `--sgf` で指定する（複数指定可）。`--mode value` または `--mode trace` を加えると片方だけ測る。次は元の6路盤で手順まで確定する計測。

```sh
cargo bench --locked -p tsumego_integration --bench sgf_search -- \
  --sgf fixtures/benchmarks/6x6_life.sgf --mode trace --budget 1000000 --runs 1
```

#### ピークメモリ（Linux）

元の6路盤で探索を実行するプロセスのピーク RSS を KiB 単位で測る。同じ手順を各版で実行する。1回の準備実行と1回の計時実行を含み、コンパイルは別プロセスで先に済ませる。

```sh
cargo bench --locked -p tsumego_integration --bench sgf_search \
  --no-run --message-format=json > /tmp/golver-bench-build.jsonl
python3 - <<'PYTHON'
import json, resource, subprocess
with open("/tmp/golver-bench-build.jsonl") as build:
    binary = next(r["executable"] for r in map(json.loads, build)
                  if r.get("target", {}).get("name") == "sgf_search" and r.get("executable"))
subprocess.run([binary, "--sgf", "fixtures/benchmarks/6x6_life.sgf",
                "--mode", "trace", "--runs", "1"], check=True)
print("peak_rss_kib", resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
PYTHON
```

### GoTools のローカル計測

GoTools の4万題を使うときは、配布条件を確認して公式の `ld40000.zip` を自分の環境に取得する。Linux・macOS・WSL の Git 管理外の専用ディレクトリを使う。次の例では、ダウンロード済み ZIP をそこに置いてから変換・計測する。 [公式配布](https://lie.math.brocku.ca/GoTools/htdocs/download.html) · [利用条件](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs)

```sh
export GOTOOLS_DATA_DIR="$HOME/.local/share/gotools-private"
mkdir -p -m 700 "$GOTOOLS_DATA_DIR"
install -m 600 "$HOME/Downloads/ld40000.zip" "$GOTOOLS_DATA_DIR/ld40000.zip"
python3 scripts/gotools_prepare.py --min-target-stones 5
python3 scripts/gotools_bench.py --name baseline --mode value --budget 10000 --runs 1 --sample-positions 512
```

変換は選定規則ごとに一度行う。旧版の入力がある場合は、Git 管理外の専用ディレクトリ内で `prepared/` を別名で保管してから変換する。配布 ZIP の初期配置を収録順（グループ名順・グループ内の記録順）で読み、手番を黒先・白先の順に与える。19路盤の半分以上を占めて盤端に接する連結した空き領域を「外」とし、そこに呼吸点を持つ連を外部石として扱う。配布版には生存対象の印がないので、外壁が単色のとき、その反対色の内側の連を石数で比べ、最大の連を生存対象にする。同数首位なら、候補の石のうち SGF 座標順（列、次いで行）で最初の石を含む連を選ぶ。対象に選ばなかった連も盤上に残る。固定ベンチマークには、選んだ連が初期配置で5子以上ある局面を採用する。石数は対象石から上下左右に同色でつながる石を数える。変換時に `--min-target-stones` を省くと下限は1子になる。`XQ` は対象から外と外部石を越えずに上下左右にたどれる全交点。内部の相手石の点も、捕獲後に着手できるよう含める。これらは golver 用の局所条件で、原典の解答は読まない。初期配置・対象・着手範囲が完全に同じなら一つにまとめる。

`prepared/source.json` に原本の SHA-256・対象連の石数の下限・除外理由別の件数を、`prepared/manifest.tsv` に各入力の問題 ID・手番・SGF の SHA-256 を保存する。現在の配布では5子以上が5,297局面・両手番10,594ケース。原典では解答手順の先頭文字が手番を示す。ベンチマークでは各局面に両手番を与えるので、原典に手順の記録がない手番も含む。`--max-cases 20` なら先頭20ケース、`--mode both` なら値と手順を計測する。途中で失敗した計測は完成扱いにせず、同じ名前の完成済み計測を上書きしない。

基準の `--sample-positions 512` は変換済みの局面を母集団とし、原典 ID に固定の接頭辞を付けた SHA-256 の小さい順に512局面を取り、その両手番を測る。局面の採否に探索結果を使わない。同じ配布 ZIP と変換規則なら同じ1,024ケースが選ばれ、`summary.json` の `input_set_sha256` で同一入力を確認できる。 [固定サンプルの計測結果](../fixtures/benchmarks/README.md#thomas-wolf-の-gotools)

次の版でも同じ予算で測り、解決・未解決の変化や訪問盤面数の増減を手元で照合できる。計測の標準出力と `summary.json` に出るのは出典、件数、集計値、実行条件、版・ハッシュ。局面と手順を含む `details.tsv`、個別入力との対応表は外部ディレクトリに保存する。

```sh
python3 scripts/gotools_bench.py --name candidate --mode value --budget 10000 --runs 1 --sample-positions 512
python3 scripts/compare-search.py "$GOTOOLS_DATA_DIR/runs/baseline/details.tsv" \
                                 "$GOTOOLS_DATA_DIR/runs/candidate/details.tsv"
```

**Gitへの混入防止。** 変換・計測は Git の作業ツリー内を保存先にすると停止する。生成する SGF と計測用の一時 SGF に `gotools-` を付ける。`.gitignore` はこの接頭辞を持つ SGF・盤面画像・TSV と、専用ディレクトリ、配布 ZIP、原本データを除外する。pre-commit はステージされたパスとファイルの内容を検査する。pre-push は送信対象の各コミットを検査するため、途中のコミットに含まれて後から消されたデータも検出する。CI はステージ相当の検査と自作データのテストを実行する。 [Git 除外設定](../.gitignore) · [pre-commit](../.githooks/pre-commit) · [pre-push](../.githooks/pre-push)

新たに clone した環境で既定のフックを使う場合は、次のコマンドでリンクを置く。既存のフックがある場合は `.githooks/` の対応する検査を呼ぶように組み込む。pre-push の検査には Git が標準入力に渡す送信予定の ref とコミットが必要。

```sh
for hook in pre-commit pre-push; do
  ln -s "$(git rev-parse --show-toplevel)/.githooks/$hook" "$(git rev-parse --git-path "hooks/$hook")"
done
```

### Wasm

ネイティブ計測と照合するには、上で作った TSV を渡す。手順つきの各行にある SGF を読み直し、ブラウザと同じ100万評価の上限で解く。通常のビルドは引数を省略できる。

```sh
bash web/build-static-preview.sh /tmp/golver-next.tsv
```

ビルド済みの公開例題の速度を測る。

```sh
node web/bench-static-fixtures.mjs 5 > /tmp/golver-wasm.json
```

公開例題18局面を、静的プレビューと同じリリース版 Wasm・着手点順・100万評価の上限で手順つきで測る。内訳はネイティブ既定と共通の17局面と元の6路盤。`one_move_two_eyes` は `static_preview = false` のためネイティブだけが測る。各例題の結果・コウ値・評価数をビルドした一覧と照合する。

計測は各局面1回の準備実行後、引数で指定した回数の中央値を取る。探索、手順の盤面再生、Wasm からの出力の JSON 化と読込を含む。初期化、SGF 読込、画面描画は計時区間の外にある。変更前後を比較する場合は各版で静的プレビューを再ビルドし、同じ `fixture`・`turn`・`target` の行を比べる。 [探索予算と結果](SEARCH.md#予算と返す結果)
