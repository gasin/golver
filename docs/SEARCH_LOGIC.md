# 死活探索ロジック（現行実装）

本ドキュメントは、`tsumego_core::solver::static_life` の現行実装を説明する。設計提案ではなく、現在の挙動を優先して記述する。

> 注記
> 現行実装の置換表は `retake_cost` をキーに含めずにコウ反復を扱っており、GHI
> （Graph History Interaction）の影響を受けうる。したがって本ドキュメントは
> 「今どう動いているか」の記録であり、ソルバの正しさを保証する仕様ではない。
> 今後の方針は、ロジック上の解を `Alive / Dead / Ko` の 3 値に限定し、探索予算
> 切れのときのみ別途 `Unknown` を返す構成へ移行する。

---

## 1. 概要

- 入口: `analyze_target_life_with_config`
- 方式: 交替ミニマックス（守り最大化、攻め最小化）
- 評価値: `LifeStatus = Alive | Ko | Unsettled | Dead`
- 深さ: `max_moves` は廃止。終了条件まで読む（反復は TT と `retake_cost` で処理）

`Unsettled` は現行実装の暫定値であり、将来の厳密ソルバの論理値としては残さない予定。
将来は `Alive / Dead / Ko` を論理値、`Unknown` を予算切れ専用の実行時結果とする。

---

## 2. 探索状態

| 要素 | 説明 |
|------|------|
| `Problem` | `board`, `to_play`, `target`, `max_region_points` |
| `defender` | target 連の色（不変） |
| `ko_ban` | コウ禁じ点（パスで `None`） |
| `retake_cost` | コウ取り返しのコスト差分追跡 |
| TT | `done_cache` / `in_progress` でメモ化と反復処理 |

現行の TT キーは局面・手番・`ko_ban` を持つが、`retake_cost` は含まない。そのため、
反復判定に履歴依存性が入る一方で、キャッシュのヒット条件は局面依存のままである。

---

## 3. 手の列挙

`enumerate_moves_for_problem(problem, config, ko_ban)` を使う。

- `restrict_moves_to_derived_region=true` なら `derive_region` 内で列挙
- それ以外は全盤列挙
- `Pass` も常に候補に含む

---

## 4. 再帰の要点

1. Benson 無条件活なら即 `Alive`
2. 攻め手番（`side != defender`）は `pick_min_for_defender`
3. 守り手番（`side == defender`）は `pick_max_for_defender`
4. 早期終了:
   - 攻め: `Dead` を見つけたら打ち切り
   - 守り: `Alive` を見つけたら打ち切り

コウ取り返し時はキャップを適用する。

- 攻め取り返し: `Dead/Ko -> Ko`（`cap_for_attacker_ko_retake`）
- 守り取り返し: `Alive/Ko -> Ko`（`cap_for_defender_ko_retake`）

---

## 5. 値の順序（守り視点）

| 値 | スコア |
|----|--------|
| Alive | 3 |
| Ko | 2 |
| Unsettled | 1 |
| Dead | 0 |

---

## 6. Ko から Dead への補正（実装済み）

攻め手番ノードで通常探索の結果が `Ko` の場合のみ、次の補正をかける。

1. attacker が `Pass` した子局面を用意
2. defender 手番で **非 `Pass` 応手**を列挙
3. その中に `Ko` または `Alive` へ維持できる手が 1 つでもあれば `Ko` 維持
4. 1 つもなければ `Ko -> Dead` に降格

実装関数:

- `defender_non_pass_can_keep_ko_or_alive_after_attacker_pass`

---

## 7. 終端・反復

- Benson 無条件活
- 守り手番で生存手なし（`any_survivor == false`）なら `Dead`
- `in_progress` と `retake_cost` 比較により反復を `Ko/Dead/Alive` 相当に折り畳み

この折り畳みは履歴依存であり、GHI のない厳密なゲーム値を直接与えるものではない。

---

## 8. 次の方針

- 論理値は `Alive / Dead / Ko` の 3 値に固定する。
- `Unknown` は時間・ノード数・メモリなどの予算切れ時にのみ返す。
- 置換表には履歴依存の暫定結果を `exact` 値として保存しない。
- コウ反復はスタック上の履歴を用いて定義し、TT の局面キーと混同しない。

---

## 関連

- コウ設計: [KO_HANDLING.md](./KO_HANDLING.md)
- 全体設計: [DESIGN.md](./DESIGN.md)
