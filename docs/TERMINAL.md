# Life and death checks

[Search](SPEC_SEARCH.md#board-and-history-checks) checks the board before adjudicating a revisit. At the displayed root a board decision ends the search with an empty move list. The [corner bent four shortcut](#corner-bent-four) runs after revisit handling and preserves first-move enumeration.

The [board terminal inventory](SEARCH_RULES.md#board-terminals) records the assumptions behind early decisions. See [verification](VERIFICATION.md#changing-move-restrictions-or-early-decisions) for the tests and their limits.

## Board checks

[BoardContext::terminal](../crates/tsumego_core/src/solver/spec_engine/board_terminal.rs) declares death when no markers remain or when each [marked component](#sealed-components) passes either [trapped atari](#trapped-atari) or [enclosure](#enclosed-targets). Different components can use different rules. Otherwise it checks each surviving target for life. One living chain suffices. If neither side is established, search continues.

Generation runs the part of the same check that can settle a move immediately. Pass the placed chain, its liberties and any captures to `placement_terminal`. A miss leaves the position open for `finish_terminal`.

- After a complete enclosure check on attack, only life remains to be tested.
- For a deferred defense, reuse the eye checks only on the chain containing the played point. Recheck if the life projection changes the board or the chain includes a permanent wall. Test all other targets normally.
- A failed eye check still requires the repeated-attack test on the actual chain and on unresolved virtual joins. Only a complete check can cache a nonterminal layout.

### Survival under repeated attack

Check each current target chain once, even if it contains multiple markers after a merge. This skips duplicate simulations only. Keep all markers for captures, repetition and [move restrictions](SEARCH_RULES.md#multiple-targets). A defending chain with a liberty outside the playing area survives. For any other target, simulate attacks without defensive replies.

1. Tentatively fill the chain’s liberties with attacking stones. Among the resulting attacking chains that contain a new stone, count those with no remaining liberty and no connection to the attacking wall. Only the chain played last can rely on the final capture for air.
2. If the count is zero or one, the target fails this survival test. This alone does not establish death.
3. Otherwise find another defending chain in the same component without external liberties whose count is zero or one. Use the real attacking wall before the first simulated capture. A capture across that wall cannot free a local liberty. Fill its liberties and remove all captured chains. If the target remains, repeat on the new board. If no other chain qualifies, the target survives.

The fill can skip starting points adjacent to a wall or to air that survives the fill. Keep those points traversable, since they can supply air to the rest of a chain.

### Independent and shared eyes

Two separate regions bounded only by one target chain and board edges suffice if each contains at least one empty point and every empty point touches the chain. Each region retains a liberty while the chain stands and one move cannot fill both. Regions may contain attackers.

For **L1**, two adjacent empty points in the playing area can form a shared eye. Only the target chain, one other defending chain and at most one board edge may border the pair. Both chains must touch both points. Virtually connect at the first point in row-major order and check for an external liberty, two independent eyes or survival under repeated attack. After an invasion, defense can connect at the other point and capture. This relies on alternating replies.

### Local life

**L2** uses a connected four- to six-point pocket of empties and attackers entirely in the area, bounded by a single actual target chain and board edges. Every point must touch that chain. Defense can pass after outside play. The build table requires at least two empty points and a defensive extension after every legal internal attack. After captures, removing the extension must split the pocket or leave one smaller qualifying pocket. Each component retains an empty point. Replies connect directly and require no threat.

![White encloses three black stones and two liberties along the top edge.](images/local-life.svg)

White is the target. After Black fills one vacancy, White captures four at the other. The remaining path can split into two eyes. Use the [pocket key](#pocket-table) regardless of outside liberties. A miss leaves other checks available. See [L1 and L2 obligations](SEARCH_RULES.md#proof-status).

### Miai for life

**L3** combines the previous L3, L4 and L5 checks. Defense must have a way to secure life for the **same marked chain** after any one attack. Two distinct winning liberties suffice. One winning liberty also suffices when attacking there would be suicide. The two moves can secure life in different ways. Only the chain being saved needs a surviving marker. A point that connects several chains counts once.

For each candidate, add one defending stone to the chain. Include every adjacent defending chain with at least two current liberties. A partner in atari could disappear before the reply. The move qualifies if a partner has an external liberty or if the enlarged chain encloses two [independent eyes](#independent-and-shared-eyes).

- In an eye already sealed before the move, every empty point must touch the enlarged chain. An attacker deeper inside can remain there.
- In an eye whose boundary includes the new stone, require every point to touch the enlarged chain, including attacking stones. Closing the eye can capture its occupants and expose new vacancies. If the attackers fill an entire eye, they lose their last liberty and the capture restores air.

The enlarged chain and the board edges must enclose each eye. Every vacancy must lie in the playing area. The flood includes attacking stones that lack a permanent outside liberty. This check has no six-point limit.

**Filtering replies.** Check existing eyes first. Keep every liberty touching another defending chain. Any other winning move `q` must close at least one new eye. Consider a point `r` inside that eye next to `q`. Each other neighbor of `r` must belong to the original chain or already touch it. Two neighbors of `r` cannot touch each other on a square grid, so `q` cannot supply that contact. The solver finds all possible `r` together, including attackers that could be captured. Only moves touching such a point or a partner need a full eye check.

When only one candidate remains and none has qualified, skip the eye check if attack can clearly play there. An empty neighbor, a permanent attacking stone or an attacking neighbor touching that wall guarantees a legal move. A neighboring attacking stone with another empty neighbor also suffices. Exclude the proposed move itself when checking for that extra liberty. A playable point still counts toward a pair of winning extensions.

```text
. A . O       . A . .
B O O O       A A 1 .
. O O O       . 2 B B
O O O O       . . B .
```

On the left, either A or B splits the corner pocket of White O. On the right, White chains A and B each have a corner eye. Either 1 or 2 connects them and keeps both eyes.

**A single protected reply.** When a winning extension has no empty neighbor or obvious connection to a permanent attacking chain, simulate the attacking placement including captures. It can still be legal if it captures a neighboring chain or joins an attacker with another liberty. A ko restriction on attack never counts as suicide. In this example T can join the defender at its right via `q` and reach outside air. Filling `a` with an attacker would put the O below `q` in atari, allowing attack to capture it at `q` and invalidating this shortcut.

```text
.TqO.
XXOXX
..a..
.....
```

The playing area consists of the first four points on the top row and the O below `q`. One attack can occupy at most one of a pair. A protected reply remains vacant because attack cannot legally play there. Every required chain has at least two liberties before the attack. A new ko ban can only fall on a previously occupied point. With defense first, a prior single-stone capture at `q` would have removed the adjacent target with it, so a surviving target rules out that ban. This argument relies on alternating play. Keep L3 out of the unconditional survival test and virtual L1 joins.

Apply the [first terminal position](SEARCH_RULES.md#first-terminal-position) convention even when playing on could cause a revisit before the reply. See the [two fixed histories](VERIFICATION.md#miai-before-a-revisit) and [verification scope](VERIFICATION.md#l1-through-l3).

### Trapped atari

**A1** settles one component on [first arrival](SEARCH_RULES.md#first-terminal-position) when all three conditions hold. No enclosure test is needed in that component.

1. All surviving markers in the component belong to one actual chain of at least two stones. Its only liberty $q$ lies in the playing area.
2. Try the defensive play at $q$ even if a ko ban would forbid it. It must be suicide or leave the resulting chain off the defending wall with exactly one liberty inside the playing area and none outside.
3. No adjacent attacking chain outside the attacking wall has a sole liberty in the playing area other than $q$. Such a chain could be captured elsewhere to create air.

Attack can take the chain at $q$ immediately. A ko ban on $q$ would require the adjacent capturing stone to be alone, which is impossible for this target chain. A defensive extension joins the chain, so it cannot impose a ko ban on the final capture. Passing clears the ban. Any other defense leaves $q$ vacant and creates no new liberty. A new ban could only cover a point just vacated by a captured stone.

The [small-board check](VERIFICATION.md#trapped-atari) verifies the local capture sequence. Preserving the optimal value from the initial position remains an [assumption](SEARCH_RULES.md#trapped-atari).

## Enclosed targets

**K1** checks each marked component that A1 did not settle. All its markers need a joint verdict. Separate wins against individual chains may require incompatible replies.

1. Find the [sealed components](#sealed-components) using the real attacking wall.
2. In each marked component, extend the wall with [K4 and K2](#virtual-walls), in that order.
3. Count [potential eyes](#eye-potential) across the pockets within that component. If any component could have two eyes, leave the decision to the life checks and search.

For example, two pockets worth one eye each in the same component prevent a K1 cutoff. One such pocket in each of two separately sealed components allows it. The [experimental status](SEARCH_RULES.md#board-terminals) describes the proof gap.

### Sealed components

Use the [geometry notation](SEARCH_RULES.md#geometry). Remove the current real attacking wall $W$ from the board $P$. A marked component $C$ is a connected component of $P \setminus W$ meeting $G$. Compute connectivity across all other points, including those outside the move mask $M$. Virtual connections never split this test.

For K1, reject a component containing a permanent defending wall stone. Require $C \subseteq M$ with one exception. If a single actual defending chain $T$ contains every marker in $G \cap C$, allow $C \subseteq M \cup T$. Capturing that chain removes every local marker. With two marked chains in the same component, a capture outside $M$ could expose unfillable air for the survivor. The move mask never changes.

A path to outside air or a permanent defending wall rules out K1 in that component. A1 can still apply because it checks the immediate extension. Combining local death checks assumes the attacker can settle all marked components in one game. The search still shares the turn, ko resources and history across the board. No local minimax values are combined.

### Eye potential

For each sealed component $C$, apply the [virtual wall rules](#virtual-walls) once, starting from **all** its surviving markers. Let $W^*$ be the resulting wall and $U$ the points still reachable from the markers through $C$ outside that wall. Use the same $U$ for every pocket in this component. These virtual connections apply only to the death check. They never place stones, change captures or modify the life test.

Extract pockets as the connected components of the following set, where $D$ denotes the defending stones.

```math
B = U \setminus (D \cup N(W^*)).
```

Defending stones and the wall margin remain available for connecting around a point. Treat unprotected attacking stones as future vacancies, both as possible eyes and as paths. A reserved connection point stays empty. A protected chain belongs to the wall even if filling the margin would take away all its liberties.

A point $p \in B$ is a candidate if all its on-board neighbors remain connected through $U \setminus \{p\}$. Otherwise it is a false eye. Three accessible diagonals suffice to connect the four neighbors of an interior point. At the edge or corner all on-board diagonals must be accessible for this shortcut. If the short paths do not suffice, check connectivity through the whole component, including paths outside the pocket.

For each pocket $Q$ assign an upper bound capped at two.

| Candidates in $Q$ | Bound |
| --- | --- |
| None | 0 |
| No two nonadjacent candidates | 1 |
| A nonadjacent pair, but the shape test bounds $Q$ at one eye | 1 |
| Otherwise | 2 (undecided) |

The shape test restores the original attackers in $Q$. Require at least one vacancy and at most six intersections. A value query first accepts a matching [corner bent four](#corner-bent-four) in its original shape. Otherwise apply [X](#at-most-one-eye), then try [required connections](#required-connections-inside-a-pocket) on a miss.

Accept $C$ if the sum of these bounds is at most one. Candidates in different pockets cannot be adjacent. The implementation therefore stops on the second nonzero pocket and needs at most one shape test. Two adjacent candidates in one pocket need no shape test unless a third candidate exists.

[Open assumptions](SEARCH_RULES.md#board-terminals) include the timing of virtual connections, captures of defending stones, seki, ko and the compatibility of local attacks across pockets. The check does not prove a forced capture in the underlying game.

### Required connections inside a pocket

When X fails, try this additional death bound on the same pocket. Let $Q$ be the pocket, $U$ the reachable area and $S$ the **actual** defending stones on the boundary of $Q$. A virtual margin point cannot be a seed. Skip this test if the rim has fewer than two stones or stays connected outside the pocket. For any $s \in S$, collect the empty points whose removal would disconnect the rim.

```math
F = \{p \in Q \cap E \mid S \not\subseteq \mathrm{Reach}(U \setminus \{p\}, \{s\})\}
```

The paths may cross other vacancies, attackers and points outside the pocket. If two routes are alternatives, neither is required. When $F$ is nonempty, test X again on $Q \setminus F$ with the original internal attackers. Require a connected remainder with a vacancy. This guarantees each remaining internal attacking chain has a liberty within the remainder. Keep the other pocket bounds, size limits and board unchanged. Never use this reduction for life or to recognize a new bent four.

For example, the two white targets T in the upper left corner need the third intersection of the top row to join. Treating it as filled leaves a two-by-two square. O represents other white stones and X the attacking wall extending along the right and bottom.

```text
...T
..TX
OOOX
```

The connectivity test proves necessity only for joining **all** rim stones. Whether abandoning a chain, a capture sequence, seki or ko can invalidate this death bound remains open. Run the differential check with `cargo test --release -p tsumego_core compare_pocket_links -- --ignored`.

### At most one eye

**X** is the predicate $\mathrm{AtMostOneEye}(Q,Q \cap A)$ used by [K1](#enclosed-targets). Count both vacancies and attackers in the size of the pocket $Q$. A match bounds this pocket at one eye. K1 still checks the other pockets and all enclosure conditions. A miss leaves this bound unknown.

Check the following shapes first. Degree counts neighbors inside $Q$.

| Shape | Condition |
| --- | --- |
| One or two points | Always |
| Three points | Attacker at degree two |
| Four-cycle | Except exactly two opposite attackers |
| Degree sequence 1,1,1,3 | Attacker at the junction with at least two empty neighbors |

The [corner bent four](#corner-bent-four) variants can also count as one eye during a value query. They do not extend the board terminal table.

For every other configuration of up to six points, consult the [pocket table](#pocket-table). Skip the lookup if the pocket touches both top and bottom edges or both left and right edges. This restriction applies only to the lookup.

For example, a four-point path with attackers on the two middle points matches the table in all 14 orientations of the straight, L and zigzag shapes. When the path spans opposite edges, X leaves it undecided.

#### Pocket table

[Rule X](#at-most-one-eye) uses the same table for central, edge and corner placements. [Build-time enumeration](../crates/tsumego_core/build.rs) groups connected shapes by translation, numbers points in row-major order and keys rows by internal adjacency. Bit $i$ of a `u64` records the attacker mask $i$. Count a point as touching the target on the central board when $d(p) \lt 4$, where $d(p)$ counts neighbors inside the pocket. Require success both with and without outside dame.

1. Defense moves first. Every vacancy must touch the target. Remove each defensive play from the pocket. Skip empty remainders and reject splits. Remove captured attackers and require the attack test for every reply. Also require it on the same pocket after filling outside dame.
2. With one vacancy, attack succeeds without outside dame. With dame, test defense with dame on the same pocket. Otherwise require a play leaving a liberty and passing the next defense test.

Defensive moves shrink the pocket and attacks reduce vacancies. Aggregating passes and outside fills, applying the central table at edges where defense may fail to connect, and preserving history remain open. See [oracle tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/pocket_oracle.rs).

### Virtual walls

For each sealed component $C$, let $G_C = C \cap G$ be its surviving markers. Begin with the real wall $W_0 = W$, the full component $U_0 = C$ and no reserved points $S_0 = \varnothing$. The reachable area $U_i$ limits where to reserve connections. Use the final wall and reachable area in the [eye test](#eye-potential).

**K4** runs once in initially closed regions. A bridge is an empty point $p \in E \cap M \cap U_0 \cap N(W_0)$ surrounded on board by attackers and touching at least one non-wall chain.

1. Try bridges touching multiple non-wall chains first, then the rest. Use row-major order within each group. Skip reserved bridges and those touching a chain already assigned.
2. Visit the non-wall chains in order of their first stone touching $p$. For each chain reserve its first unused liberty in $E \cap M \cap U_0$ other than $p$. If any chain lacks a spare, discard this attempt without backtracking.
3. On success reserve $p$ and the spares immediately. After scanning all bridges, add the protected chains to the wall together. Carry the reserved points and recomputed reachable region into K2.

With the spares free, playing at $p$ first would be suicide for defense. Filling a spare allows attack to connect at $p$.

#### Two-point connections

**K2** applies the same connection test in every layer. If K4 added chains, take its updated wall, reservations and reachable region as the starting sets for K2.

1. Scan reachable attacking chains outside the wall in row-major order of their first reachable point. Use the wall as it stood at the start of the layer.
2. For each chain, reserve the first two unused empty points in row-major order within $U_i \cap M$ touching both the chain and the wall. Skip the chain if fewer than two exist. Reservations take effect immediately and persist across layers.
3. Add all qualifying chains to the wall together. Only the next layer can use them as part of the wall.

For added chains $J_i$ and newly reserved points $L_i$, update the sets as follows.

```math
\begin{aligned}
W_{i+1} &= W_i \cup J_i \\[0pt]
S_{i+1} &= S_i \cup L_i \\[0pt]
U_{i+1} &= \mathrm{Reach}(U_i \setminus J_i,G_C)
\end{aligned}
```

Repeat until no further chain can join. No other pocket or layer can spend a reserved bridge, spare or pair point again.

The intended defense against an invasion of a reserved pair is to answer at its partner. K4 responses take priority. Reservations never overlap and connections depend on earlier layers only. This argument leaves [history and the joint kill open](SEARCH_RULES.md#proof-status).

## Value shortcut

### Corner bent four

After revisit handling, the solver assumes death for these five-point corner forms and their symmetries for either turn. The shape check ignores the ko ban and prior moves. A revisit that already has a ruling keeps that ruling. Keep all legal first moves and allow trial play. The L lies entirely inside the move area and stops short of other corners. It must be a real pocket surrounded by defending stones and board edges.

- If all targets share the enclosing chain and no outside liberties or other playable vacancies remain, the original shortcut applies directly.
- Otherwise allow that specific pocket as an extra match for X in the [eye test](#eye-potential). Require zero candidates in the other pockets of that component. Every other marked component must pass A1 or K1 independently. This extension is experimental. Never use a pocket obtained by filling the wall boundary for this match.

![Upper-left corner forms A, B and B′. A has unequal arms, B has equal arms and B′ leaves the corner empty.](images/corner-bent-four.svg)

Black attacks. Filling an end lets Black capture at the other. The vacant corner in B′ is suicidal for White. Black can wait for threats to expire. In `bent-001` Black passing yields death, `ab` ko and `da` life.
