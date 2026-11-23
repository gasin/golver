# ゲームモデルの共通フィクスチャ

[`cases.json`](cases.json) に、[Lean のゲームモデル](../../lean/GameModel.lean) と [Rust の探索](../../crates/tsumego_core/src/solver/game_model.rs) が共有する盤上遷移と期待値を置く。根とすべての合法初手に加え、連続パスやコウの取り返しを含む手順を確認する。`Ko` では資源差と、初手からのパス・コウ材の消費順まで一致することを確認する。

| ケース | 対象 |
| --- | --- |
| `ordinary_ko` | 本コウ。双方の取り返しと、パスで相手にコウを解消させる手順。 |
| `two_stage_ko` | 二段コウ。直接取り返す手と、パスを挟んでもう一方のコウに移る手。初期資源差を変えた場合も含む。 |
| `one_approach_two_stage_ko` | 一手ヨセ二段コウ。白が E2（点 `1`）に打つ手と、パスして黒の E5（点 `5`）を許す手。 |
| `mannen_ko_cycles` | 万年コウの部分モデル。A1、B1、D1（点 `0`、`1`、`2`）の着手でたどれる周期と連続パス。 |
| `bent_four_in_the_corner` | 隅の曲がり四目。外側の黒石を固定した局所盤面の遷移と、連続パス後に攻めが仕掛ける場合の評価。 |

盤面と着手点は、ケース内で固定の整数 ID を持つ。`placements` はコウによる制約を適用する前の盤上着手を並べ、表にない組は盤上の非合法手を表す。`terminals` は盤面だけで決まる `alive` / `dead` を与える。根は盤面、手番、コウ禁じ手、初期資源差を指定する。`checks.path` の `[]` は根、`null` はパス、数値は盤上着手を表す。

`expected` の `entryResources` は `Ko` の周期入り時点の資源差で、`passes` と `koThreats` は初手からの各資源の消費側を順番に並べる。`Alive` と `Dead` では資源差と消費列の欄にゼロと空列を入れる。

実行手順は [Cloud での開発](../../docs/CLOUD_DEVELOPMENT.md#動作確認) を参照。Rust 側の照合だけを実行するには、リポジトリルートで `cargo +1.94.0 test -p tsumego_core --test game_model_fixtures --locked` を実行する。
