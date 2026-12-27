# Life and death checks

[Search](SPEC_SEARCH.md#board-and-history-checks) checks the board before adjudicating a revisit. At the displayed root a board decision ends the search with an empty move list. The [corner bent four shortcut](#corner-bent-four) runs after revisit handling and preserves first-move enumeration.

The [board terminal inventory](SEARCH_RULES.md#board-terminals) records the assumptions behind early decisions. See [verification](VERIFICATION.md#changing-move-restrictions-or-early-decisions) for the tests and their limits.

## Board checks

[BoardContext::terminal](../crates/tsumego_core/src/solver/spec_engine/board_terminal.rs) checks for capture of all targets, [trapped atari](#trapped-atari) and [enclosure](#enclosed-targets). Any one suffices for death. Otherwise it checks each surviving target for life. One living chain suffices. If neither side is established, search continues.

Generation runs the part of the same check that can settle a move immediately. Pass the placed chain, its liberties and any captures to `placement_terminal`. A miss leaves the position open for `finish_terminal`.

- After a complete enclosure check on attack, only life remains to be tested.
- For a deferred defense, reuse the eye checks only on the chain containing the played point. Recheck if the life projection changes the board or the chain includes a permanent wall. Test all other targets normally.
- A failed eye check still requires the repeated-attack test on the actual chain and on unresolved virtual joins. Only a complete check can cache a nonterminal layout.

### Survival under repeated attack

A defending chain with a liberty outside the playing area survives. For any other target, simulate attacks without defensive replies.

1. Tentatively fill the chain’s liberties with attacking stones. Among the resulting attacking chains that contain a new stone, count those with no remaining liberty and no connection to the attacking wall. Only the chain played last can rely on the final capture for air.
2. If the count is zero or one, the target fails this survival test. This alone does not establish death.
3. Otherwise find another defending chain without external liberties whose count is zero or one. Fill its liberties and remove all captured chains. If the target remains, repeat on the new board. If no other chain qualifies, the target survives.

### Independent and shared eyes

Two separate regions bounded only by one target chain and board edges suffice if each contains at least one empty point and every empty point touches the chain. Each region retains a liberty while the chain stands and one move cannot fill both. Regions may contain attackers.

For **L1**, two adjacent empty points in the playing area can form a shared eye. Only the target chain, one other defending chain and at most one board edge may border the pair. Both chains must touch both points. Virtually connect at the first point in row-major order and check for an external liberty, two independent eyes or survival under repeated attack. After an invasion, defense can connect at the other point and capture. This relies on alternating replies.

### Local life

**L2** uses a connected four- to six-point pocket of empties and attackers entirely in the area, bounded by a single actual target chain and board edges. Every point must touch that chain. Defense can pass after outside play. The build table requires at least two empty points and a defensive extension after every legal internal attack. After captures, removing the extension must split the pocket or leave one smaller qualifying pocket. Each component retains an empty point. Replies connect directly and require no threat.

![White encloses three black stones and two liberties along the top edge.](images/local-life.svg)

White is the target. After Black fills one vacancy, White captures four at the other. The remaining path can split into two eyes. Use the [pocket key](#pocket-table) regardless of outside liberties. A miss leaves other checks available. See [L1 and L2 obligations](SEARCH_RULES.md#proof-status).

### Trapped atari

**A1** declares death on the [first arrival](SEARCH_RULES.md#first-terminal-position) when all three conditions hold.

1. All surviving markers belong to one actual chain of at least two stones. Its only liberty $q$ lies in the playing area.
2. Try the defensive play at $q$ even if a ko ban would forbid it. It must be suicide or leave the resulting chain off the defending wall with exactly one liberty inside the playing area and none outside.
3. No adjacent attacking chain outside the attacking wall has a sole liberty in the playing area other than $q$. Such a chain could be captured elsewhere to create air.

Attack can take the chain at $q$ immediately. A ko ban on $q$ would require the adjacent capturing stone to be alone, which is impossible for this target chain. A defensive extension joins the chain, so it cannot impose a ko ban on the final capture. Passing clears the ban. Any other defense leaves $q$ vacant and creates no new liberty. A new ban could only cover a point just vacated by a captured stone.

The [small-board check](VERIFICATION.md#trapped-atari) verifies the local capture sequence. Preserving the optimal value from the initial position remains an [assumption](SEARCH_RULES.md#trapped-atari).

## Enclosed targets

Start with the actual attacking wall. If the [pocket and exterior tests](#eye-potential) apply, their eye count decides whether to declare death. If the count permits two eyes, stop this check and continue with the life tests.

Only when the decomposition fails does the solver retry with the actual target and no pocket distinction. This fallback can use [virtual walls](#virtual-walls).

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

**When the decomposition applies.** Require all of the following conditions.

```math
\begin{aligned}
&\varnothing \ne L_V \subseteq M,\quad V \cap H_D = \varnothing,\quad \lvert K\rvert \le 1 \\[0pt]
&\forall C \in F,\quad C \subseteq M \\[0pt]
&\forall C \in K,\quad C \cap D = \varnothing \\[0pt]
&\forall C \in K,\quad \mathrm{AtMostOneEye}(C,C \cap I) \\[0pt]
&\forall C \in F \setminus K,\ C \cap I \ne \varnothing \Rightarrow C \cap Q = \varnothing
\end{aligned}
```

With one pocket require $Q = \varnothing$ for death. With none require no nonadjacent pair in $Q$. Each exterior component containing removable attackers must remain eyeless after their removal. The area condition excludes routes to external defenders since they touch an external liberty.

### At most one eye

**X** is the predicate $\mathrm{AtMostOneEye}(C,C \cap I)$ used by [K1](#eye-potential). Count both vacancies and attackers in the size of the pocket $C$. A match bounds this pocket at one eye. K1 still requires the exterior test and the other enclosure conditions. A miss leaves this bound unknown.

Check the following shapes first. Degree counts neighbors inside $C$.

| Shape | Condition |
| --- | --- |
| One or two points | Always |
| Three points | Attacker at degree two |
| Four-cycle | Except exactly two opposite attackers |
| Degree sequence 1,1,1,3 | Attacker at the junction with at least two empty neighbors |

For every other configuration of up to six points, consult the [pocket table](#pocket-table). Skip the lookup if the pocket touches both top and bottom edges or both left and right edges. This restriction applies only to the lookup.

For example, a four-point path with attackers on the two middle points matches the table in all 14 orientations of the straight, L and zigzag shapes. When the path spans opposite edges, X leaves it undecided.

#### Pocket table

[Rule X](#at-most-one-eye) uses the same table for central, edge and corner placements. [Build-time enumeration](../crates/tsumego_core/build.rs) groups connected shapes by translation, numbers points in row-major order and keys rows by internal adjacency. Bit $i$ of a `u64` records the attacker mask $i$. Count a point as touching the target on the central board when $d(p) \lt 4$, where $d(p)$ counts neighbors inside the pocket. Require success both with and without outside dame.

1. Defense moves first. Every vacancy must touch the target. Remove each defensive play from the pocket. Skip empty remainders and reject splits. Remove captured attackers and require the attack test for every reply. Also require it on the same pocket after filling outside dame.
2. With one vacancy, attack succeeds without outside dame. With dame, test defense with dame on the same pocket. Otherwise require a play leaving a liberty and passing the next defense test.

Defensive moves shrink the pocket and attacks reduce vacancies. Aggregating passes and outside fills, applying the central table at edges where defense may fail to connect, and preserving history remain open. See [oracle tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/pocket_oracle.rs).

### Virtual walls

Start with the actual target $T$, attacking wall $W_0 = W$ and no reserved points. Extend the wall for eye testing only.

```math
U_0 = \mathrm{Reach}(T \cup (M \setminus W_0),T),
\qquad S_0 = \varnothing
```

The region is closed at layer $i$ if $N(U_i) \subseteq M \cup T \cup W_i$. Apply the exterior eye test with $V=T$, $R=U_i \setminus T$ and wall $W_i$. Test the original wall first. If the region is closed and has no pair of nonadjacent eye candidates, declare death. Otherwise try the connections below and retest only if the wall grows.

**K4** runs once in initially closed regions. A bridge is an empty point $p \in E \cap M \cap U_0 \cap N(W_0)$ surrounded on board by attackers and touching at least one non-wall chain.

1. Try bridges touching multiple non-wall chains first, then the rest. Use row-major order within each group. Skip reserved bridges and those touching a chain already assigned.
2. Visit the non-wall chains in order of their first stone touching $p$. For each chain reserve its first unused liberty in $E \cap M \cap U_0$ other than $p$. If any chain lacks a spare, discard this attempt without backtracking.
3. On success reserve $p$ and the spares immediately. After scanning all bridges, add the protected chains to the wall together. Carry the reserved points and recomputed reachable region into K2.

With the spares free, playing at $p$ first would be suicide for defense. Filling a spare allows attack to connect at $p$.

#### Two-point connections

**K2** applies the same connection test in every layer. If K4 added chains, take its updated wall, reservations and reachable region as the starting sets for K2. The initial closure test determines how many layers are allowed.

1. Scan reachable attacking chains outside the wall in row-major order of their first reachable point. Use the wall as it stood at the start of the layer.
2. For each chain, reserve the first two unused empty points in row-major order within $U_i \cap M$ touching both the chain and the wall. Skip the chain if fewer than two exist. Reservations take effect immediately and persist across layers.
3. Add all qualifying chains to the wall together. Only the next layer can use them as part of the wall.

For added chains $J_i$ and newly reserved points $L_i$, update the sets as follows.

```math
\begin{aligned}
W_{i+1} &= W_i \cup J_i \\[0pt]
S_{i+1} &= S_i \cup L_i \\[0pt]
U_{i+1} &= \mathrm{Reach}(U_i \setminus J_i,T)
\end{aligned}
```

**Initially closed region.** Repeat until no further chain can join. If the wall grew through K4 or K2, check the final region once for a pair of nonadjacent eye candidates. Absence of such a pair gives death under K1.

**Initially open region.** Try only one layer, even if it closes the region. For death, require closure after that layer, no nonadjacent pair of eye candidates and all of the following for $R_1 = U_1 \setminus T$.

```math
\begin{aligned}
U_1 &= U_0 \setminus J_0 \\[0pt]
L_0 &\subseteq R_1 \subseteq N(T) \\[0pt]
\lvert R_1 \cap E \cap N(W_1)\rvert &\ge 2
\end{aligned}
```

Answer an invaded pair at its partner, prioritize K4 responses, otherwise connect any outstanding pair. Reservations never overlap and connections depend on earlier layers only. This local argument leaves [history and K1 open](SEARCH_RULES.md#proof-status).

## Value shortcut

### Corner bent four

After revisit handling, with empty interval history and no ban, the solver assumes death for these five-point corner forms and their symmetries for either turn and any resource stage. Keep all first moves. The board remains open for trial play. All targets share one enclosing chain. The L lies entirely inside the area, stops short of other corners and leaves no external target liberties or other playable vacancies.

![Upper-left corner forms A, B and B′. A has unequal arms, B has equal arms and B′ leaves the corner empty.](images/corner-bent-four.svg)

Black attacks. Filling an end lets Black capture at the other. The vacant corner in B′ is suicidal for White. Black can wait for threats to expire. In `bent-001` Black passing yields death, `ab` ko and `da` life.
