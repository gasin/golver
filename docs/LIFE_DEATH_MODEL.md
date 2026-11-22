# 詰碁の局所死活とコウのモデル

この文書は、対象点への石の定着を生存条件とする先行案。再訪時の資源差分で判定する現行案は [詰碁のゲームモデル](GAME_MODEL.md) を参照。

## 1. 状態と固定入力

```text
P = {A, D}                    A は攻め、D は守り
G = (S, M, s0, turn, next, T_A, T_D, holds)

S, M          有限集合（状態、手）
s0 ∈ S        初期状態
turn : S → P
next : S × M ⇀ S              ⇀ は部分関数
T_A, T_D      有限集合。T_D ≠ ∅。
holds : S × {(p,x) | p ∈ P, x ∈ T_p} → {0,1}
```

攻め側の生存も調べる場合は `T_A ≠ ∅`。

## 2. 状態の値域と同一性

`s ∈ S`。盤面や資源を使う場合は `S` の成分として与える。過去を参照するルールも、合法手を決める情報を `S` に含める。

## 3. 合法手と遷移

```text
Moves(s)      = {m ∈ M | next(s,m) が定義される}
Step(s,m,s')  ⇔ m ∈ Moves(s) ∧ next(s,m) = s'
Step(s,m,s')  ⇒ turn(s') ≠ turn(s)

V = s0 から Step の有限列で到達できる状態の集合
```

同じ状態から可能な続きは等しい。再訪は `Step` の辺として扱う。経路上の再訪で決めた値を他の経路に流用する場合は GHI の検証が要る。 [既存の探索案](SEARCH_LOGIC.md#7-終端反復) · [Kishimoto・Müller](https://cdn.aaai.org/AAAI/2004/AAAI04-102.pdf)

## 4. 終端状態と最大プレイ

```text
Terminal = {s ∈ V | Moves(s) = ∅}

プレイ ρ = s₀, m₀, s₁, m₁, …    各 i で Step(sᵢ,mᵢ,sᵢ₊₁)
最大(ρ)  ⇔ ρ が無限 ∨ 最後の状態が Terminal に属する

sρ(i) = ρ の i 番目の状態（i = 0, 1, …）
        有限プレイで i が末尾を越える場合は最後の状態
```

`sρ` による末尾の反復は評価用。`Terminal = ∅` も許す。

## 5. プレイの評価と勝敗

`Σ_p` は、側 `p` の非終端の有限履歴ごとに合法手を選ぶ戦略の集合。両側の戦略が始点 `s` から定める最大プレイを `ρ_s(σ_A,σ_D)` と書く。

```text
Survives(p,ρ) ⇔ ∃x ∈ T_p, ∃N ∈ ℕ, ∀i ≥ N, holds(sρ(i),p,x) = 1

Win(p,s,W)    ⇔ ∃σ_p ∈ Σ_p, ∀σ_opp(p) ∈ Σ_opp(p), W(ρ_s(σ_A,σ_D))

Alive(s)      ⇔ Win(D,s, ρ ↦ Survives(D,ρ))
Dead(s)       ⇔ Win(A,s, ρ ↦ ¬Survives(D,ρ))

¬Survives(D,ρ) ⇔ ∀x ∈ T_D, ∀N ∈ ℕ, ∃i ≥ N, holds(sρ(i),D,x) = 0
```

## コウの開始権と判定

`E` は盤外条件の空でない有限集合。`e₀ ∈ E` はコウ材なしの条件。`s(e,p)` は条件 `e` で側 `p` を初手とする始点。`L(e)` は問題に指定された初手からの局所判定（`Alive` または `Dead`）。

開始候補の辺 `a` ごとに、条件 `e` を共通とする二つの検査を与える。`L⁺(e,a)` では直後の無償の取り返しを加え、`L⁻(e,a)` では直後の取り返しをすべて除く。変更は初回応手の辺に限る。

```text
Relevant(a)     ⇔ ∃e ∈ E, L⁺(e,a) ≠ L⁻(e,a)
First(ρ)        = ρ の最初の Relevant な辺。なければ ⊥。
actor(a)        = 辺 a の手番側

Starts(p,ρ)     ⇔ ∃a, First(ρ) = a ∧ actor(a) = p
CanStart(e,p)   ⇔ Win(p, s(e,p), ρ ↦ Starts(p,ρ))

Ready(e,p,a)    ⇔ 辺 a の直前で相手の使用可能なコウ材が空
                     ∧ 辺 a の直後が p の局所勝ち
Prepared(e,p)   ⇔ Win(p, s(e,p), ρ ↦ ∃a,
                     First(ρ) = a ∧ actor(a) = p ∧ Ready(e,p,a))

Mutual          ⇔ shared ∧ ∀r ∈ P, ∀p ∈ P,
                     Win(p, s(e₀,r), ρ ↦ Survives(p,ρ))

Mixed           ⇔ {L(e) | e ∈ E} = {Alive, Dead}
AllAlive        ⇔ ∀e ∈ E, L(e) = Alive
Latent          ⇔ Mutual ∧ ∃e ∈ E, ∃p ∈ P, CanStart(e,p)
```

`shared` は争う場所の共有を表す入力。`Ready` が参照するコウ材の使用範囲も入力で与える。 [Wolf の分析 第3・4節](https://library.slmath.org/books/Book56/files/26wolf.pdf)

| 条件 | 判定 |
| --- | --- |
| `Mixed` | `Ko` |
| `AllAlive ∧ Latent` | `Ko（持ち合いあり）` |
| `AllAlive ∧ ¬Latent` | `Alive` |
| `∀e ∈ E, L(e) = Dead` | `Dead` |

## 外部利得とコウ同士の比較

```text
q_p ∈ ℕ                       側 p の初期機会数
u_p : S → {0,…,q_p}            残りの機会数。u_p(s0) = q_p。
Outside の辺                   手番側の u_p を 1 減らす
他の辺                         両側の u_p を保つ

net(s)     = (q_D − u_D(s)) − (q_A − u_A(s))
gain(ρ)    = lim(i→∞) net(sρ(i))
local(ρ)   = 1 if Survives(D,ρ), 0 otherwise
payoff(ρ)  = (local(ρ), gain(ρ))    辞書式順序

Value(s)   = max_(σ_D) min_(σ_A) payoff(ρ_s(σ_A,σ_D))
Value_e(m) = 条件 e で初手 m を固定した場合の Value
```

`Outside` は高々 `q_A + q_D` 回なので `gain` は存在する。固定条件の最善手は、守り番では `argmax_m Value_e(m)`、攻め番では `argmin_m Value_e(m)`。

`M_E` は `E` の全条件で合法な候補手の集合。`Value_e(m) = (l_e(m), g_e(m))` とし、`d_e(m) = g_e(m)`（守り番）、`d_e(m) = −g_e(m)`（攻め番）とする。

```text
m ≻ n ⇔ (∀e ∈ E, l_e(m) = l_e(n))
       ∧ (∀e ∈ E, d_e(m) ≥ d_e(n))
       ∧ (∃e ∈ E, d_e(m) > d_e(n))

残す手 = {m ∈ M_E | ¬∃n ∈ M_E, n ≻ m}
```

## 検証モデルの設計

### 生存の検査

```text
T_D = {x₀,…,xₙ₋₁}   （n ≥ 1、順序を固定）
検査状態 = (s,i,round)
初期値   = (s0,0,0)

次の観測 s' に対して
  holds(s',D,xᵢ) = 1  ⇒ (i',round') = (i,0)
  holds(s',D,xᵢ) = 0  ⇒ (i',round') = ((i+1) mod n, [i = n−1])

¬Survives(D,ρ) ⇔ round = 1 が無限回現れる。
```

`[条件]` は真なら `1`、偽なら `0`。終端では評価用の反復観測を明示的に加える。検査状態数は高々 `2n|S|`。 [一般化 Büchi 条件](https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.MFCS.2016.25)

### 戦略証明書

証明する側の各非終端状態で一手を指定した表を `σ` とする。`Gσ` は、その側の手を `σ` に固定し、相手の全応手と終端での評価用の辺を残したグラフ。

| 主張 | 検査条件 |
| --- | --- |
| 攻めが `Dead` を保証 | `Gσ` に、到達可能で全状態が `round = 0` の閉路がない。 |
| 守りが `Alive` を保証 | `Gσ` に、到達可能で `round = 1` を含む閉路がない。 |
| `CanStart`、`Prepared` | 最初の開始を記録する。目標までの各手で自然数の順位が減り、目標前の終端や相手による先行開始がない。 |
| 値が `v` | 守りの `payoff ≥ v` と攻めの `payoff ≤ v` の証明書を確認する。 |

```text
payoff ≥ (1,g) ⇔ Survives(D,ρ) ∧ gain(ρ) ≥ g
payoff ≥ (0,g) ⇔ Survives(D,ρ) ∨ gain(ρ) ≥ g
gain(ρ) ≥ g    ⇔ net(sρ(i)) < g となる i が有限個
```

### 証明義務と検証例

- **Lean**。観測の同値性、戦略検査の健全性と完全性、`Alive(s) xor Dead(s)`、`max min = min max`。 [Lean の証明検証](https://lean-lang.org/doc/reference/latest/ValidatingProofs/)
- **TLC**。有限の手書きグラフで期待値と照合する。一巡の記憶は、対象三つ・周期 1〜4 の 4,680 通りの観測列で照合済み。 [TLC の公式資料](https://lamport.azurewebsites.net/tla/tools.html)

| 入力 | 確認する値 |
| --- | --- |
| 守り番から `holds` が真の終端を選べる | `Alive` |
| `holds` が真と偽を交互に通るしかない（対象一つ） | `Dead` |
| 二つの対象が交互に保持されるしかない | `Dead` |
| 同じ局所結果で利得プロファイルが `(1,0)` と `(0,1)` | 比較不能 |

実盤面での確認項目は、万年コウの `Mutual` と `CanStart`、隅の曲がり四目の片側の `CanStart` と `Prepared`、一手ヨセコウの盤外利得。各 SGF に対象・初手・盤外条件を添える。 [万年コウ](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-12.html) · [隅の曲がり四目](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-07-1.html) · [一手ヨセコウ](https://www.nihonkiin.or.jp/match/kiyaku/shikatsu-10.html)

## 囲碁の盤面からグラフを作る場合

ここでは盤面規則を使って、第1節の入力を生成する。盤面状態から `turn(s) = p`、`holds(s, p, x) = (B(x) = p)` を得る。初期の対象連が呼吸点を共有する場合を持ち合い検査の `shared` の候補とする。コウ開始候補は、次の禁じ点を立てる着手の辺とし、対応する禁じ点への着手を取り返しとする。比較用グラフでは、指定された盤外条件を両方の始点に設定し、許す側の取り返しに `Place` を使う。

この段階で、初期状態と観測が一致すること、盤面規則の各合法手がグラフの対応する辺を持つこと、グラフの各辺が盤面規則に従うことを検証する。手書きグラフでの検査結果から実盤面の死活を主張するには、この対応が必要となる。

### 盤面の固定入力と状態

一つの問題と一つの盤外条件に対し、一つのゲームを定義する。`A` は攻め側、`D` は守り側、`opp(p)` は側 `p` の相手とする。

| 固定入力 | 値域と制約 |
| --- | --- |
| 盤 `X` | 正の整数 `n` に対して、縦横の座標が `0` から `n - 1` までの交点の集合。上下左右に一マス離れた点を隣接とする。 |
| 初期盤面 `B0` と初手 `p0` | `B0` は `X` から `{Empty, A, D}` への関数。`p0 ∈ {A, D}`。同色石の隣接連結成分を連とし、連に隣接する空点を呼吸点とする。 |
| 固定点 `F` と着手領域 `R` | `F ⊆ X` の各点には初期石がある。守りの対象石の印 `t_D` は `B0(t_D) = D` を満たす。`R` は、`t_D` 以外の固定点を `X` から除いたグラフで `t_D` を含む連結成分。実際に石を置ける候補点は `R \ F`。 |
| 対象点 `T_D` と `T_A` | `T_D` は `X \ F` の非空部分集合で、生き直す場所を含めて指定する。持ち合いを調べるときは、同じ値域から `T_A` を選び、攻めの初期対象石の印 `t_A` も `B0(t_A) = A` を満たすよう指定する。 |
| コウ材 `H_A` と `H_D` | 互いに素な有限のコウ材 ID 集合。各 ID `t` に、所有者の相手が一手で潰せるかを示す真偽値 `removable(t)` と、使用可能な `(B, x)` の集合 `scope(t)` を付ける。`B` は盤面、`x ∈ R \ F` は取り返し点。コウ材の使用に対して相手が応じることを抽象化の前提とする。 |
| 盤外利得の機会 `q_A` と `q_D` | 各側の初期機会数。ともに有限の非負整数。 |

状態は `s = (B, p, k, h_A, h_D, u_A, u_D)` とする。

### 盤面状態の各成分の値域

| 成分 | 値域と制約 |
| --- | --- |
| `B` | `X` から `{Empty, A, D}` への関数。`F` 上では `B0` と一致し、固定点を含まない連は呼吸点を一つ以上持つ。`B0` もこの条件を満たす。 |
| `p` | `{A, D}`。現在の手番。 |
| `k` | `None`、または `Some(x)`。`Some(x)` の `x` は `R \ F` に属する `B` の空点で、手番側のコウ禁じ点。 |
| `h_A`, `h_D` | それぞれ `H_A`, `H_D` の部分集合。各側の未使用かつ有効なコウ材。 |
| `u_A`, `u_D` | それぞれ `0..q_A`, `0..q_D` の整数。各側の残りの盤外利得機会。 |

上表を満たすタプル全体を `S` とする。初期状態は `s0 = (B0, p0, None, H_A, H_D, q_A, q_D)`。二つの状態が等しいのは全成分が等しいときとする。

### 盤面状態の合法手と遷移

`Place(B, p, x)` はコウ禁じ点を参照しない部分関数とする。`x ∈ R \ F` が空点なら `p` の石を置き、`x` に隣接する相手の連のうち、呼吸点も固定点も持たない連を同時に取り除く。`B'` はその結果の盤面、`C` は取った石の交点集合とする。着手後に `x` を含む連に呼吸点があれば `(B', C)` を返し、条件を満たさなければ未定義とする。

石を置いた後の禁じ点 `nextBan(B, p, B', C)` は、`C = {y}` かつ `Place(B', opp(p), y)` が定義され、その結果の盤面が `B` と一致するときに `Some(y)`、それ以外では `None` とする。

手の集合 `M` は `Play(x)`（`x ∈ R \ F`）、`Retake(t)` と `Neutralize(t)`（`t ∈ H_A ∪ H_D`）、`Outside`、`Pass` からなる。`Step(s, m, s')` は、次の表に従って `s` から手 `m` で `s'` に進む関係とする。合法手は共通して `p' = opp(p)` とし、表に記載のない成分は元の値を保つ。表の合法条件が成り立たない手に遷移先は存在しない。

| 手 `m` | 合法条件 | 更新する成分 |
| --- | --- | --- |
| `Play(x)` | `k ≠ Some(x)` かつ `Place(B, p, x)` が定義される | `Place` の返り値 `(B', C)` を使い、盤面を `B'`、禁じ点を `nextBan(B, p, B', C)` にする。 |
| `Retake(t)` | `k = Some(x)`、`t ∈ h_p`、`(B, x) ∈ scope(t)`、`Place(B, p, x)` が定義される | `Play` と同じ盤面・禁じ点の更新を行い、`h_p` から `t` を除く。 |
| `Neutralize(t)` | `t ∈ h_opp(p)` かつ `removable(t) = true` | `h_opp(p)` から `t` を除き、`k' = None` とする。 |
| `Outside` | `u_p > 0` | `u'_p = u_p - 1`、`k' = None` とする。 |
| `Pass` | 常に合法 | `k' = None` とする。 |

`Retake` はコウ立て、相手の応手、取り返しを一つの遷移にまとめる。`Neutralize` と `Outside` は一手を使い、局所盤面を保つ。コウ材と利得機会を増やす遷移はない。到達可能状態の集合 `V` は、`s0` を含み `Step` の遷移先について閉じた最小の `S` の部分集合とする。

この盤面規則では各状態で `Pass` が合法なので `Terminal = ∅`。連続パスや同じ状態への再訪も遷移表のとおりに扱う。

過去に現れた盤面の再現を禁じる positional superko を採用する場合は、既出盤面の集合を状態に加える。同じ `s` でも、着手先の盤面が片方の履歴にだけ出現済みなら、その手の合法性が異なる。situational superko なら、既出の `(盤面, 次の手番)` を記録する。いずれを採用する場合も、パスや一遷移にまとめた盤外着手を既出判定にどう反映するかを遷移規則として定める。
