# ソルバの探索設計

この文書は `--legacy-rules` で使う互換エンジンを記述する。既定の明示着手範囲ソルバは [tsumego-spec](https://github.com/gasin/tsumego-spec) に従う。

## 現在の本線

履歴付きの比較探索で値を確定し、手順の復元は確定値を受け取って別に行う。通常の比較は深さ優先で進み、CNN を指定した広い局面では、履歴付きの証明数探索、初手への応手の分割、有限手数の盤面終端証明を予算に応じて試す。補助探索で得た境界も、通常の比較と同じ再訪・裁定・資源の規則に従う。 [探索の段階](SEARCH.md#比較探索と最善手順) · [キャッシュの再利用条件](SEARCH.md#キャッシュと履歴依存)

## 抽象操作と契約

探索は、状態を調べ、継続する場合に合法手を列挙して、各手の着手後の状態を評価する。無限区間を記録するパス対の直後にもう一度パスした場合は、次の手番側が決着を選ぶ場合の値も評価する。全選択肢を読む形を基準とし、実装は着手順と枝刈りで評価する子を絞る。

```text
evaluate(state):
    match inspect(state):
        Resolved(value):     return value
        Adjudicate(request): return evaluate_pass_adjudication(request)
        Continue(state):     return best(player(state), [
            choice_value(state, choice) for choice in legal_choices(state)
        ])
```

`choice_value` は `Settle` なら永久待ちの裁定値を求め、着手なら着手直後の終端値を返すか次の状態を評価する。`best` は攻めなら最小、守りなら最大の値を選ぶ。 [永久待ちの裁定](GAME_MODEL.md#裁定値と待ちの最善値) · [値の順序](GAME_MODEL.md#順序と局面の値)

| 責務 | 改善時に守る契約 | Rust の実装 |
| --- | --- | --- |
| 盤面操作 | 問題設定・盤面・手番・着手から盤上着手の結果を決める。盤面終端は盤面で決める。実盤面と抽象遷移図は同じ探索に渡せる。 | [`Game`](../crates/tsumego_core/src/solver/game_model.rs)、[`LocalGame`](../crates/tsumego_core/src/solver/local_game.rs) |
| ゲーム規則 | 値の探索、手順復元、指定手順の再生は、同じ履歴と規則から同じ再訪先・無限パス区間・可能な選択を得る。 | [再訪の分類](../crates/tsumego_core/src/solver/game_model/repetition.rs)、[盤面終端の照合と着手の適用](../crates/tsumego_core/src/solver/game_model.rs) |
| 着手順 | 通常探索・連続パス後の判定・生死の手数探索で、合法手を試す優先順位を共有する。有利な盤面終端への着手を先頭に置くことは、一手勝ちの打ち切りの前提。同順位の手は入力順を保つ。 | [試行順と同順位のテスト](../crates/tsumego_core/src/solver/game_model/move_order.rs) |
| 比較と枝刈り | 証明済みの下界と上界で値を挟む。全応手が必要な比較は、途中の応手が残っていれば続ける。同じ値になりうる枝は、手数や辞書順で最善手順が変わり得る限り読む。 | [通常比較](../crates/tsumego_core/src/solver/game_model.rs)、[証明数探索](../crates/tsumego_core/src/solver/game_model/proof_number.rs)、[補助探索への予算配分](../crates/tsumego_core/src/solver/game_model/terminal_probe.rs) |
| キャッシュ | 盤上着手の結果は盤面・手番・点で再利用できる。終端証明は履歴との照合を経て使う。比較探索の上下界は履歴を含むキーと資源の復元条件に従う。 | [盤面と着手](../crates/tsumego_core/src/solver/local_game.rs)、[終端証明](../crates/tsumego_core/src/solver/terminal_proofs.rs)、[上下界の保存](../crates/tsumego_core/src/solver/game_model/proof_cache.rs) |
| 結果と手順 | 値が同じでも、勝つ側・負ける側それぞれの手数と辞書順まで照合する。再判定の選択は追加0手。予算切れを報告する。 | [生死の手数と手順復元](../crates/tsumego_core/src/solver/game_model/extreme_trace.rs)、[コウの手順復元](../crates/tsumego_core/src/solver/game_model.rs)、[Wasm の再生](../crates/tsumego_wasm/src/lib.rs) |

## 改善の採用基準

性能改善は同じ SGF・着手点順・予算で、変更前後の値のみと手順つきを計る。確定した値（コウの資源差と消費順を含む）、手順、無限区間、終端理由を照合したうえで、まず実際に訪れた異なる盤面数を比較する。延べ評価回数と実行時間も併記する。キャッシュの保存形式や保持期間を変える場合には、重い局面でピーク常駐メモリも計る。 [比較コマンド](VERIFICATION.md#ネイティブ) · [6路盤の実測](benchmarks/search-states.md)

| 観測した差 | 次に調べる箇所 |
| --- | --- |
| 値のみの探索で訪問盤面が多い | 着手順、有利な終端の発見、比較探索で上下界を確定するまでの応手。 |
| 訪問盤面が同程度で、延べ評価が多い | 同じ盤面に至る履歴と資源の違い、上下界のキー、終端証明の再利用条件。共有範囲を変えるときは、異なる履歴が同じ盤面に合流する小さな遷移図でも検証する。 |
| 値は少ない評価で確定し、手順つきで増える | 生死なら抵抗側の最長手順の証明、コウなら同値の最短手順の再探索。 |

意図して規則を変える場合は、違いが現れる最小の遷移図または SGF と、その局面の期待値を残す。探索だけを改善するときも同じ回帰テストを使える。 [フィクスチャの使い分け](../fixtures/README.md)
