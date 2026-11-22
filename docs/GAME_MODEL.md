# 詰碁のゲームモデル

局所盤面、合法手、最初の再訪までの手順、およびその値を定義する。探索結果は `Alive`、`Dead`、優劣付きの `Ko` の三種類とする。資源差分は守りに有利な方向を正とする。

対応する型と関数は [Lean のモデル定義](../lean/GameModel.lean) にある。

## 型と初期状態

```text
B                  有限の局所盤面集合
P = {attack, defense}
opp : P → P        攻めと守りを入れ替える関数
Q                  有限の盤上着手点集合
M = {Pass} ⊎ {Play(p) | p ∈ Q}

C = B × P × 𝒫(Q)
c = (b, t, K) ∈ C  盤面、手番、コウ禁じ手の集合
R = ℤ × ℤ         パス差分、コウ材差分
v ∈ R             初手から現時点までの資源差分
e ∈ R             初期の盤外資源差。問題全体で固定し、双方同じなら (0, 0)

Entry = C × R × M
State = C × R × List(Entry)
H = [h₀, …, hₙ₋₁] ∈ List(Entry)
hᵢ = (cᵢ, vᵢ, mᵢ)  時点 i の局面、差分、その局面で選んだ手
s = (c, v, H) ∈ State
s₀ = (c₀, (0, 0), [])
```

`𝒫(Q)` は `Q` の部分集合全体を表す。`H` は根から現在までの履歴であり、探索途中の評価にも引き継ぐ。有効な状態は `s₀` から以下の遷移をたどって得られる。

`R` の加算と減算は成分ごとに行う。順序にはパス差分を優先する辞書式順序を用いる。`Δpass` は守りのパス回数から攻めのパス回数を、`Δko` は攻めのコウ材使用数から守りのコウ材使用数を引いた値である。

## 盤面の関数と合法手

```text
BoardResult = {Alive, Dead}
terminal : B → Option(BoardResult)
Place : B × P × Q → Option(B)
```

`terminal` は盤面だけで終端かどうかと、その場合の結果を返す。具体的な判定方法はこのモデルの外で定める。`Place` はコウ禁じ手を適用する前の盤上着手を表し、盤上の規則で着手できない場合は `none` を返す。

探索を続ける状態で選べる手と、その着手後の盤面を次で定める。

```text
Legal(c) = {Pass} ∪ {Play(p) | p ∈ Q, Place(b, t, p) ≠ none}

boardAfter(c, Pass)    = b
boardAfter(c, Play(p)) = b'    if Place(b, t, p) = some(b')
```

コウ禁じ手の点に打つときは、その一手の一部としてコウ材を一つ使う。コウ禁じ手以外への盤上着手は通常着手だけを含む。資源差分 `v` と初期資源差 `e` は合法手に影響しない。

| 手 `m` と手番 `t` | 増分 `d(c, m) ∈ R` |
| --- | --- |
| 守りが `Pass` | `(+1, 0)` |
| 攻めが `Pass` | `(−1, 0)` |
| 守りが `p ∈ K` に `Play(p)` | `(0, −1)` |
| 攻めが `p ∈ K` に `Play(p)` | `(0, +1)` |
| `p ∉ K` に `Play(p)` | `(0, 0)` |

着手後も盤面が非終端なら、手番とコウ禁じ手を次で更新する。パスにも同じ式を適用する。

```text
b' = boardAfter(c, m)
t' = opp(t)
K' = {p ∈ Q | Place(b', t', p) = some(b)}
c' = (b', t', K')
v' = v + d(c, m)
H' = H ++ [(c, v, m)]
```

`K'` は、次に打った後の盤面が、その手から見て二手前の盤面に戻る点の集合である。`K'` の要素数を高々一つと証明できる盤面規則では、着手点一つまたは `none` で表せる。

## 停止と遷移

```text
Value = Dead | Ko(r, u) | Alive
r ∈ R
TieBreak = List(P) × List(P)  パスとコウ材使用それぞれの着手側の列
u ∈ TieBreak

seen(H) = {cᵢ | 0 ≤ i < length(H)}
```

`leafₑ(s) : Option(Value)` を次の順で評価する。

1. `terminal(b) = some(result)` なら `some(result)` を返す。ここでは `BoardResult` の値を同名の `Value` に写す。
2. `c ∈ seen(H)` なら、`cⱼ = c` となる `j` を使い、`some(repeatValueₑ(s, j))` を返す。有効な履歴では `j` は一意である。
3. それ以外なら `none` を返す。

`leafₑ(s) = none` のときだけ、`m ∈ Legal(c)` に対する次の手順を定義する。

```text
AdvanceResult = Done(BoardResult) | Continue(State)
advance : {(s, m) | terminal(b) = none, c ∉ seen(H), m ∈ Legal(c)} → AdvanceResult

advance(s, m) =
  Done(result)         if terminal(boardAfter(c, m)) = some(result)
  Continue(c', v', H') otherwise
```

盤面の終端に達した手はそこで結果を返す。終端盤面に便宜上手番やコウ禁じ手を付ける場合、その値は任意であり、評価には影響しない。`Continue` で再訪に達した場合は、次の `leafₑ` で止まる。

## 再訪時の値

現在時点を `n = length(H)`、再訪先を `j < n` とする。周期に含まれる着手は `mⱼ, …, mₙ₋₁` であり、周期内の資源差分は `v − vⱼ` である。

```text
repeatValueₑ(s, j) =
  Alive                      if v − vⱼ >lex (0, 0)
  Dead                       if v − vⱼ <lex (0, 0)
  Ko(e + vⱼ, tieBreak(H))     if v − vⱼ = (0, 0)
```

同じ周期を繰り返したとき、非ゼロの差分は同じ向きに累積する。双方が周期内で同じだけ資源を消費した場合も差分はゼロである。ゼロの場合の `Ko` には、周期入り時点の資源差 `e + vⱼ` を記録する。

`tieBreak(H)` は `0 ≤ i < n` を時系列にたどり、初手から最初の再訪に至る手までに資源を使った側を、資源ごとに列として記録する。

```text
passes(H)    = [tᵢ | mᵢ = Pass]
koThreats(H) = [tᵢ | mᵢ = Play(p) かつ p ∈ Kᵢ]
tieBreak(H)  = (passes(H), koThreats(H))
```

## 順序と局面の値

`lift : BoardResult → Value` は、盤面の結果を同名の値に写す。守り視点で `Dead < Ko(r, u) < Alive` とする。`Ko(r, u)` 同士では、まず周期入り時点の資源差 `(r.pass, r.ko)` を辞書式順序で比べ、同点なら `u` を比較する。

`u` 同士は、先にパス列を比較し、同点ならコウ材使用列を比較する。各列は守り視点で次の値に写す。

| 資源 | 守りが使った場合 | 攻めが使った場合 |
| --- | ---: | ---: |
| パス | +1 | −1 |
| コウ材 | −1 | +1 |

各列の先頭から照合し、最初に異なる値で順序を定める。両方の列が終われば同点とする。片方だけが終わった場合、その位置の値を中立の `0` とし、もう片方の次の値と比べる。たとえば、パス列 `[守り, 攻め]` は `[守り, 攻め, 守り]` より小さく、`[守り, 攻め, 攻め]` より大きい。

```text
childValueₑ(Done(result)) = lift(result)
childValueₑ(Continue(s')) = Vₑ(s')

Vₑ(s) =
  w                                                         if leafₑ(s) = some(w)
  max { childValueₑ(advance(s, m)) | m ∈ Legal(c) }            if leafₑ(s) = none and t = defense
  min { childValueₑ(advance(s, m)) | m ∈ Legal(c) }            if leafₑ(s) = none and t = attack
```

`Vₑ(s₀)` の構成子が問題の分類を与える。`Ko` の比較結果にかかわらず、分類は `Ko` である。セキに相当する局面も、共通の合法手と評価規則から値が決まる。

各側の戦略は、着手を続ける自分の手番の状態ごとに `Legal(c)` の手を一つ選ぶ関数とする。両者の戦略と開始状態が与えられれば、選ばれた手を `advance` でたどった手順の値が定まる。

## Lean に移す際の証明義務

1. **履歴の不変条件。** 有効な状態の履歴に含まれる `cᵢ` は互いに異なる。`leafₑ(s) = none` のときだけ履歴に `c` を追加するので、この性質は各 `Continue` で保存される。よって最初の再訪先 `j` は一意に定まる。
2. **合法手の存在と有限性。** `Legal(c)` は常に `Pass` を含み、`Q` が有限なので有限である。したがって、着手を続ける局面の最大値と最小値は空集合に対して定義する必要がない。
3. **再帰の停止。** `C` は有限である。各 `Continue` で `seen(H)` の要素数が一つ増えるため、`|C| − |seen(H)|` が再帰呼び出しごとに減る。初期状態からの手数は高々 `|C|` である。
4. **結果の一意性と戦略との対応。** 再訪先と履歴から抽出する各資源消費列は一意であり、葉の値が定まる。有限の手順木について、守りは `Vₑ(s)` 以上を、攻めは `Vₑ(s)` 以下を保証できることを示す。とくに `Alive` は守りの生存保証、`Dead` は攻めの死亡保証に対応する。

[Lean の基礎補題](../lean/LifeDeathCore.lean) には、最初の停止時点の存在条件と一意性、最初の停止における終端と再訪の排他性、観測の有限リストによる停止上界、および `Alive` と `Dead` の排他性がある。停止補題への入力は、観測 `c` と、盤面を経由して定める終端判定である。
