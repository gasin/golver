# ゲームモデルの共通フィクスチャ

盤面遷移と期待値を同じ JSON から読み、Lean と Rust で旧無限パス規則と初回再訪規則を照合する。`Ko` は周期入り時点の資源差と、初手からのパス・コウ材の消費列を照合する。無限パスの区間も記録どおりに比較する。 [共通データ](cases.json) · [旧無限パス規則の Lean モデル](../../lean/InfinitePass.lean) · [初回再訪規則の Lean モデル](../../lean/GameModel.lean) · [標準規則の検証](../../docs/VERIFICATION.md)

| ケース | 対象 |
| --- | --- |
| `ordinary_ko` | 本コウ。双方の取り返しと、パスで相手にコウを解消させる手順。 |
| `two_stage_ko` | 二段コウ。直接取り返す手と、パスを挟んでもう一方のコウに移る手。初期資源差を変えた場合も含む。 |
| `one_approach_two_stage_ko` | 一手ヨセ二段コウ。白が E2（点 `1`）に打つ手と、パスして黒の E5（点 `5`）を許す手。 |
| `mannen_ko_cycles` | 万年コウの部分モデル。A1、B1、D1（点 `0`、`1`、`2`）の着手でたどれる周期と連続パス。 |
| `bent_four_in_the_corner` | 隅の曲がり四目。外側の黒石を固定した局所盤面の遷移と、連続パス後に攻めが仕掛ける場合の評価。 |
| `infinite_pass_before_ko` | 無限パスからコウに入る例。双方の初手と、無限区間の後に有限のパスが残る消費順を確認する。 |
| `omega_exit_order` | 4つの非終端盤面を持つ遷移図。同じ資源差のコウの消費順と、コウ禁を解くパスに続く3回のパスから盤上着手に戻る手順。 |

7ケースすべてに、両規則で根と全合法初手の期待値がある。隅の曲がり四目の抽象図は103盤面あり、旧無限パス規則の黒番の根だけでネイティブにコンパイルした Lean の全幅探索が約66秒かかる。この図の `slowLeanInfinite` は、黒番・白番の根と初手の計8件を Lean の `--slow` 実行に含める指定。Rust は通常のテストでこの8件も検証する。実盤面からの判定は SGF でも確認する。 [隅の曲がり四目の SGF 期待値](../sgf/cases/bent_four_reference/ko_rules.toml)

盤面と着手点は、ケース内で固定の整数 ID を持つ。`placements` はコウによる制約を適用する前の盤上着手を並べ、表にない組は盤上の非合法手を表す。`terminals` は盤面だけで決まる `alive` / `dead` を与える。根は盤面、手番、コウ禁じ手、初期資源差を指定する。`checks.path` の `[]` は根、`null` はパス、数値は盤上着手を表す。

`infiniteExpected` は旧無限パス規則、`expected` は最初の連続パス再訪で裁定する参照規則の期待値。各手順には適用する規則の欄を1つ以上指定する。たとえば参照規則がすでに裁定した盤面から物理パスを続ける手順には `infiniteExpected` だけを指定する。ある根で検証する規則ごとに、その根とすべての合法初手の期待値を記録する。

`entryResources` は `Ko` の周期入り時点の資源差で、`passes` と `koThreats` は初手からの各資源の消費側を順番に並べる。`passes` の `{ "repeat": ["attack", "defense"] }` は攻め側から始まる無限区間を表す。`Alive` と `Dead` では資源差と消費列の欄にゼロと空列を入れる。

リポジトリルートで `bash scripts/check-lean.sh` を実行すると Lean の定理と通常のフィクスチャを検証できる。全件の照合には `bash scripts/check-lean.sh --slow` を使う。同じモデルを Lean 同梱の `leanc` でコンパイルして実行する。Rust 側は `cargo test -p tsumego_core --test game_model_fixtures --locked` で同じ期待値と照合する。 [開発環境の準備](../../docs/CLOUD_DEVELOPMENT.md#動作確認)
