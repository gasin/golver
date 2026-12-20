# Life and death checks

[Search](SPEC_SEARCH.md#board-and-history-checks) checks the board before adjudicating a revisit. At the displayed root a board decision ends the search with an empty move list. The [corner bent four shortcut](#corner-bent-four) runs after revisit handling and preserves first-move enumeration.

The [rule inventory](SEARCH_RULES.md#proof-status) records the assumptions behind early decisions. See [verification](VERIFICATION.md#changing-move-restrictions-or-early-decisions) for the tests and their limits.

## Board checks

[BoardContext::terminal](../crates/tsumego_core/src/solver/spec_engine/board_terminal.rs) returns death if all targets have been captured or the [enclosure test](#enclosed-targets) succeeds. Otherwise it checks each surviving target for life. One living chain suffices. If neither side is established, search continues.

### Survival under repeated attack

A defending chain that reaches its external wall or has a liberty outside the playing area survives. For other chains, simulate attacks without defensive replies. If the attacker can fill all target liberties, the chain fails this survival test. Otherwise capture another defending chain whose liberties can all be filled and repeat. If no such capture is possible, the target survives.

### Independent and shared eyes

After defense, two separate regions bounded only by one target chain and board edges suffice if all their empty points touch the chain. Each region retains a liberty while the chain stands and one move cannot fill both. Regions may contain attackers.

For **L1**, two adjacent empty points enclosed by two defending chains, each touching both points, can share an eye if the region touches at most one board edge. Virtually connect at one point and test life. After an invasion, defense can connect at the other point and capture. This relies on alternating replies.

### Local life

**L2** uses a connected four- to six-point pocket of empties and attackers entirely in the area, bounded by a single actual target chain and board edges. Every point must touch that chain. Defense can pass after outside play. The build table requires at least two empty points and a defensive extension after every legal internal attack. After captures, removing the extension must split the pocket or leave one smaller qualifying pocket. Each component retains an empty point. Replies connect directly and require no threat.

![White encloses three black stones and two liberties along the top edge.](images/local-life.svg)

White is the target. After Black fills one vacancy, White captures four at the other. The remaining path can split into two eyes. Use the [pocket key](#pocket-table) regardless of outside liberties. A miss leaves other checks available. See [L1 and L2 obligations](SEARCH_RULES.md#proof-status).

## Enclosed targets

First evaluate eye potential with the actual wall. [Virtual walls](#virtual-walls) can extend that wall for this test. Use the [pocket table](#pocket-table) to bound the number of eyes inside an enclosed region.

### Eye potential

[Enclosed death](../crates/tsumego_core/src/solver/spec_engine/closed_dame.rs) assumes **K1** at the **first cutoff**. The test ignores turn, ko ban and resources. [Later histories can differ](SEARCH_RULES.md#why-history-matters). A potential eye can stay empty while the target connects to all its on-board neighbors. Include reachable capturable stones as future empty points. A false eye fails if connection requires filling it.

Use the [geometry notation](SEARCH_RULES.md#geometry). Write $\mathrm{Comp}(U)$ for the connected components of $U$. With no survivors the caller declares death. Otherwise let $g$ be the first surviving representative in row-major order.

**Target and wall.** Let $T$ be the target chain, $L$ its liberties, $W$ the attacking wall and $I$ the other attackers. Require $G \subseteq T$ and $L \subseteq M$.

```math
\begin{aligned}
T &= \mathrm{Reach}(D,\{g\}) \\[0pt]
L &= E \cap N(T) \\[0pt]
W &= \mathrm{Reach}(A,H_A \cup N(E \setminus M)) \\[0pt]
I &= A \setminus W \\[0pt]
U &= P \setminus (T \cup W)
\end{aligned}
```

**Shared liberties.** In each component $C$ of $U$, test whether the target can reach every neighbor of $p$ while leaving $p$ vacant. Exclude points adjacent to the wall.

```math
\begin{aligned}
Q_0(C) = \{\,p &\in C \setminus N(W) \mid \\[0pt]
  N(\{p\}) &\subseteq \mathrm{Reach}((T \cup C) \setminus \{p\},T)\,\}
\end{aligned}
```

Ignore closed eyeless regions $J$ only when comparing shared liberties. Keep all liberties in open or potentially eyed regions.

```math
\begin{aligned}
J &= \bigcup_{\substack{C \in \mathrm{Comp}(U),\ C \subseteq M \\ Q_0(C) = \varnothing}} C \\[0pt]
L' &= L \setminus J
\end{aligned}
```

A chain qualifies if it touches every remaining liberty. Take the union $S$ of these chains once, without iterating. The virtual target $V$ retains the added chains' own liberties. Its liberties are $L_V = E \cap N(V)$. Dame generation stays unchanged.

```math
S =
\begin{cases}
\displaystyle\bigcup_{\substack{C \in \mathrm{Comp}(D \setminus T) \\ L' \subseteq N(C)}} C
  & L' \ne \varnothing \\[0pt]
\varnothing & L' = \varnothing
\end{cases}
```

```math
V =
\begin{cases}
T \cup S & S \subseteq M \\[0pt]
T & \text{otherwise}
\end{cases}
```

**Pockets and exterior.** Let $U_V = P \setminus (V \cup W)$. Collect the components of $U_V$ touching $V$ in $F$. An internal pocket has no boundary outside $V$. Let $K$ be the set of pockets and $R$ the union of the other components.

```math
\begin{aligned}
F &= \{ C \in \mathrm{Comp}(U_V) \mid C \cap N(V) \ne \varnothing \} \\[0pt]
B(C) &= N(C) \setminus (C \cup V) \\[0pt]
K &= \{ C \in F \mid B(C) = \varnothing \} \\[0pt]
R &= \bigcup_{C \in F \setminus K} C
\end{aligned}
```

Test exterior eye potential with the virtual target.

```math
\begin{aligned}
Q = \{\,p &\in R \setminus N(W) \mid \\[0pt]
  N(\{p\}) &\subseteq \mathrm{Reach}((V \cup R) \setminus \{p\},V)\,\}
\end{aligned}
```

**Death test.** Combine the internal shape and exterior eye potential only when all the following conditions hold.

```math
\begin{aligned}
&\varnothing \ne L_V \subseteq M,\quad V \cap H_D = \varnothing,\quad \lvert K\rvert \le 1 \\[0pt]
&\forall C \in F,\quad C \subseteq M \\[0pt]
&\forall C \in K,\quad C \cap D = \varnothing \\[0pt]
&\forall C \in K,\quad \mathrm{AtMostOneEye}(C,C \cap I) \\[0pt]
&\forall C \in F \setminus K,\ C \cap I \ne \varnothing \Rightarrow C \cap Q = \varnothing
\end{aligned}
```

With one pocket require $Q = \varnothing$ for death. With none require no nonadjacent pair in $Q$. An exterior containing removable attackers must remain eyeless after removal. The area condition excludes routes to external defenders since they touch an external liberty. If decomposition fails, revert to actual $T$ and test the closed reachable exterior with no pocket. Neither moves nor shared board data change.

$\mathrm{AtMostOneEye}(C,C \cap I)$ accepts [X2](#pocket-table) or the following shapes. Degree counts neighbors inside $C$.

| Shape | Condition |
| --- | --- |
| One or two points | Always |
| Three points | Attacker at degree two |
| Four-cycle | Except exactly two opposite attackers |
| Four-point path (X1) | Exactly both middle points occupied by attackers |
| Degree sequence 1,1,1,3 | Attacker at the junction with at least two empty neighbors |

### Virtual walls

Start with the actual target $T$, attacking wall $W_0 = W$ and no reserved points. Extend the wall for eye testing only.

```math
U_0 = \mathrm{Reach}(T \cup (M \setminus W_0),T),
\qquad S_0 = \varnothing
```

The region is closed at layer $i$ if $N(U_i) \subseteq M \cup T \cup W_i$.

**K4** runs once before paired connections in initially closed regions. Consider $p \in E \cap M \cap U_0 \cap N(W_0)$ surrounded on board by attackers. Prefer points touching multiple distinct non-wall chains, then single chains, in index order. Require an unreserved point and all adjacent non-wall chains still unassigned. In order of smallest touching stone index, reserve one distinct spare liberty per chain from unused $E \cap M \cap U_0$ excluding $p$, lowest index first. Roll back the entire attempt on failure without backtracking. On success reserve $p$, add the chains, then update the wall, reservations and reachability before K2. Playing at $p$ first would be suicide for defense. Filling a spare allows attack to connect at $p$.

**K2 and K3** scan remaining reachable attacking chains by index. Reserve the first two unused empty points touching both chain and current wall in $U_i \cap M$, skipping chains without a pair. For added chains $J_i$ and reserved points $L_i$, update the wall, reservations and reachable region together.

```math
\begin{aligned}
W_{i+1} &= W_i \cup J_i \\[0pt]
S_{i+1} &= S_i \cup L_i \\[0pt]
U_{i+1} &= \mathrm{Reach}(U_i \setminus J_i,T)
\end{aligned}
```

Repeat until no addition. Each addition consumes at least two points. Test for insufficient nonadjacent eyes. Originally open regions allow only one layer and require closure, insufficient eyes and all of the following for $R_1 = U_1 \setminus T$.

```math
\begin{aligned}
U_1 &= U_0 \setminus J_0 \\[0pt]
L_0 &\subseteq R_1 \subseteq N(T) \\[0pt]
\lvert R_1 \cap E \cap N(W_1)\rvert &\ge 2
\end{aligned}
```

Answer an invaded pair at its partner, prioritize K4 responses, otherwise connect any outstanding pair. Reservations never overlap and connections depend on earlier layers only. This local argument leaves [history and K1 open](SEARCH_RULES.md#proof-status).

### Pocket table

**X2** accepts listed pockets up to six points including attackers, excluding pockets touching opposite edges. Apply the same exterior test $Q$. [Build-time enumeration](../crates/tsumego_core/build.rs) groups connected shapes by translation, numbers points in row-major order and keys rows by internal adjacency. Bit $i$ of a `u64` records the attacker mask $i$. Count a point as touching the target on the central board when $d(p) \lt 4$, where $d(p)$ counts neighbors inside the pocket. Require success both with and without outside dame. Beyond the direct shapes this adds 18 shapes and 78 configurations up to symmetry, or 517 oriented configurations.

1. Defense moves first. Every vacancy must touch the target. Remove each defensive play from the pocket. Skip empty remainders and reject splits. Remove captured attackers and require the attack test for every reply. Also require it on the same pocket after filling outside dame.
2. With one vacancy, attack succeeds without outside dame. With dame, test defense with dame on the same pocket. Otherwise require a play leaving a liberty and passing the next defense test.

Defensive moves shrink the pocket and attacks reduce vacancies. Aggregating passes and outside fills, applying the central table at edges where defense may fail to connect, and preserving history remain open. See [oracle tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/pocket_oracle.rs).

### Corner bent four

After revisit handling, with empty interval history and no ban, the solver assumes death for these five-point corner forms and their symmetries for either turn and any resource stage. Keep all first moves. The shortcut does not mark a terminal board. All targets share one enclosing chain. The L lies entirely inside the area, stops short of other corners and leaves no external target liberties or other playable vacancies.

![Upper-left corner forms A, B and B′. A has unequal arms, B has equal arms and B′ leaves the corner empty.](images/corner-bent-four.svg)

Black attacks. Filling an end lets Black capture at the other. The vacant corner in B′ is suicidal for White. Black can wait for threats to expire. In `bent-001` Black passing yields death, `ab` ko and `da` life.
