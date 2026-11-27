# SGF フィクスチャ

ゴールデンは **`cases/<slug>/`** に集約する（`case.toml` + `problem.sgf` の同居）。スキーマは [`cases/README.md`](cases/README.md) を参照。

## ディレクトリ

| パス | 内容 |
|------|------|
| **`cases/`** | 回帰テスト・Web 一覧のソース（1 ケース = `case.toml` + `problem.sgf`） |

## `case.toml` の `[expect]`

- **`load` / `validate` の期待文字列**は、それぞれ [`LoadProblemError::stable_tag`](../../crates/tsumego_sgf/src/error.rs) / [`ValidationError::stable_tag`](../../crates/tsumego_core/src/validation_error.rs) と一致させる。成功時は **`ok`**。
- **`life`**: 死活の期待（**`Alive`** / **`Dead`** / **`Unsettled`** / **`Ko`** / **`-`**）。

`XQ` 付きの問題は履歴ベースの探索、`XQ` のない問題は互換の死活判定で照合する。 [ソルバの入口](../../docs/DESIGN.md#ソルバの入口)

- **`[expect].load`**: `cargo test -p tsumego_sgf` の `tests/fixtures.rs`
- **`[expect].validate` / `[expect].life`**: `cargo test -p tsumego_integration` の `tests/sgf_acceptance.rs`

## コウの規則変更を比較する

特徴的なコウでは、盤面の `problem.sgf` と同じディレクトリに `ko_rules.toml` を置く。初期盤面、着手点 `XQ`、固定石 `MA` は SGF で共有し、同じ入力に対して規則ごとの期待値を比較する。

| SGF ケース | 確認する形 |
|---|---|
| [`ordinary_ko_model`](cases/ordinary_ko_model/) | 本コウ |
| [`two_stage_ko_reference`](cases/two_stage_ko_reference/) | 二段コウ。5路盤で黒先、黒 `eb` が生存対象 |
| [`false_two_stage_ko_reference`](cases/false_two_stage_ko_reference/) | 偽二段コウ。取り返しと、白のパスを挟んだ移行 |
| [`bent_four_reference`](cases/bent_four_reference/) | 隅の曲がり四目 |
| [`one_approach_ko_reference`](cases/one_approach_ko_reference/) | 一手ヨセコウ |
| [`one_approach_two_stage_ko_reference`](cases/one_approach_two_stage_ko_reference/) | 一手ヨセ二段コウの、黒がヨセてから取り返す枝 |
| [`mannen_ko_reference`](cases/mannen_ko_reference/) | 万年コウ |
| [`pass_wait_ko`](cases/pass_wait_ko/) | 守り側が連続パスで仕掛けを待てる5路盤 |

出典は [日本棋院の死活例7-1](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-07-1.html)、[死活例10](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-10.html)、[死活例12](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-12.html)、[星川愛生棋士の2図・6図](https://corestoryofgo.seesaa.net/article/495016485.html)。

`[scenarios.<名前>]` に `first_pass_revisit` と `infinite_pass` を置く。前者は最初の連続パスで再判定する比較用の規則、後者は無限パス区間を使う現行の標準規則の期待値。標準規則では禁じ手のないパス対を無限区間にし、その後さらに1回パスすると盤上着手または追加0手での決着を選ぶ。禁じ手を消すパスは、この区間の前に有限の1手として記録する。 [現行の探索](../../docs/SEARCH.md#パスだけの再訪)

- 初手と対象は SGF の `PL` と `TR` が既定値。`to_play = "B"` または `target = "bb"` で上書きできる。外部資源の初期差は `(0, 0)`。
- `status` は `Alive`、`Dead`、`Ko`。`Ko` は周期入り時点の `pass_difference` と `ko_threat_difference`、初手からの消費順 `passes` と `ko_threats` を持つ。差分の正方向は守り側。消費側は `"B"` と `"W"` で記録する。
- `passes = ["B", { repeat = ["B", "W"] }]` は、黒パスのあとに黒・白のパスが無限に続く列を表す。無限区間の後にパスがある場合は、`repeat` の後ろにその色を書く。
- 両プロファイルで初期局面の値を照合する。`move_budget` の既定値は 250,000。`after = ["da", "ba", "aa", "ba"]` のように、盤面の生死または再訪に達するまでの手順を SGF 座標で与えると、その値を照合する。パスは `"pass"` で記録する。無限パス側の再生手順だけを変えるときは `infinite_after` を使う。決着は手順に追加せず、その手番までの盤上着手とパスを指定する。
- `reference_only = true` は、二つの規則を比較する Rust テストで探索を省略し、期待値の形式と比較表だけを確認する。静的プレビューの検証では、初期局面に対応する `infinite_pass` の期待値として照合する。

```sh
cargo test -p tsumego_integration --test sgf_ko_rules --locked -- --nocapture
```

コマンドは両規則の期待値をケースごとに表示する。値が変わる行は `changed` と表示する。実行対象でいずれかのプロファイルが期待値と異なる場合は失敗する。二段コウと一手ヨセ二段コウの抽象遷移図の初期局面と応手は [ゲームモデルの共通フィクスチャ](../game_model/README.md) で照合する。

## 静的プレビューとベンチマーク

静的プレビューのビルドは `XQ` 付きの初期局面を本番と同じ Wasm で計算する。`after`／`infinite_after` のないシナリオは `infinite_pass` を照合する。初期局面の期待を `case.toml` に置く場合は `[expect.preview]` を使い、`Ko` の場合は資源差と消費順まで記録する。通常の `[expect].life` が `Alive` または `Dead` の場合は、これを既定の期待値として使う。期待値を保存していない例は計算結果を表示する。

同じ初期局面に複数の期待値がある場合、値を一致させる。`static_preview = false` を指定したケースは静的プレビューの一覧から外す。ベンチマークでは同じ一覧と着手点順を使う。 [実行手順](../../docs/VERIFICATION.md)
