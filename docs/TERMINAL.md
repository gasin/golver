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

**K1** uses one test for any number of surviving target chains. It assumes a joint kill if every marked component passes. Separate wins against individual chains may require incompatible replies. A failed check leaves the life tests and search available.

### Sealed components

Use the [geometry notation](SEARCH_RULES.md#geometry). Let $W$ be the actual attacking wall. Choose any marked chain $T$. Use its stones outside the move mask $M$ for connectivity only when it carries every surviving marker.

```math
B = \begin{cases}
(M \cup T) \setminus W & G \subseteq T \\
M \setminus W & \text{otherwise}
\end{cases}
```

If several target chains survive, capturing one outside $M$ can expose an unfillable liberty for another. If all markers lie on one chain, its capture ends the problem. The move mask itself never changes.

Require $G \subseteq B$. For each connected component $C$ of $B$ containing a surviving marker, reject K1 if $C$ contains a permanent defending wall stone or $\partial C \not\subseteq W$. Board edges need no wall.

### Eye potential

For each $p$ in $C \setminus (D \cup N(W))$, remove $p$ and check whether all its on-board neighbors remain connected through $C \setminus \{p\}$. Keep $p$ as an eye candidate exactly when they do. If no two candidates are nonadjacent, accept $C$. Otherwise continue below.

All defending stones can carry a path, including unmarked chains. None is an eye candidate. Attacking stones inside the room may become vacancies. This geometric test never merges actual chains or changes the target markers. Excluding future vacancies at captured defending stones is an experimental assumption.

Let $I$ be the attackers in $C$. Reserve disjoint [direct connections](#two-point-connections) to $W$ in one round. Let $U$ be the attackers without a reserved pair. The remaining empty points away from all attackers are

```math
H = (C \cap E) \setminus N(W \cup I).
```

For $p \in H$, a seed set $S$ can connect around $p$ if

```math
N(\{p\}) \subseteq \mathrm{Reach}(C \setminus (I \cup \{p\}), S).
```

Accept a component if any of the following tests succeeds.

1. **No unprotected attackers.** If $U$ is empty, accept at most one point in $H$. For two nonadjacent points, also accept if either cannot connect around the other.
2. **One bounded pocket.** Find a component $Q$ of the non-defending points in $C$ containing all of $U$. Its entire on-board boundary must consist of defending stones. Use the bordering stones $S = \partial Q$ as simultaneous seeds for the exterior test only. They may belong to different chains. Require [X](#at-most-one-eye) to bound $Q$ at one eye using the attackers in $Q \cap U$. Start at every boundary stone and test the remaining points $R = H \setminus Q$.

   - If $R$ is empty, accept. For a single point, accept if the boundary cannot connect around it through $C \setminus I$.
   - For two or more points, require $U \ne \varnothing$ and defending stones at **every** on-board neighbor of each point in $R$. For each $p \in R$ separately, allow all other points in $C$ as connections, including attackers and other holes. Accept only if every test fails to reach at least one neighbor.

     ```math
     \forall p \in R,\quad N(\{p\}) \not\subseteq \mathrm{Reach}(C \setminus \{p\}, S).
     ```

3. **Open pocket along the wall (experimental).** For the death test only, grant the defender every empty intersection directly adjacent to the actual attacking wall, all at once. This is a shape test even at points where a real defensive play would be suicide. Let $F$ be these intersections and $Q$ the remaining non-defending points.

   ```math
   F = C \cap E \cap N(W), \qquad Q = ((C \cap E) \cup I) \setminus F.
   ```

   Require one connected $Q$ of at most six points, touching $F$ and containing a vacancy. Each attacking chain in $I$ must retain at least one liberty in $Q$. Apply [X](#at-most-one-eye) to $Q$ with **all** of $I$ present. If the fill would capture a chain or split the pocket, this test gives no verdict. It does not change the board, grant actual moves or apply to the life test. The assumption is that this grant cannot hide a defensive resource such as a capture sequence, seki or ko.

If the first assignment leaves unprotected attackers and no test succeeds, retry tests 1 and 2 with [K4 and successive K2 layers](#virtual-walls). Start from the real wall with a fresh set of reservations for the whole component. Use **all** surviving markers in that component as flood seeds after each extension. No bridge, spare liberty or pair point can be spent twice. Recompute $U$ using only this second assignment, without combining it with the first one. The eye tests retain the original geometry, including all stone positions and possible eye points. Only the set of protected attackers changes. This retry also applies when all markers belong to one chain.

The search conservatively skips tests 1–3 and the retry when $|H| > 7$. In test 2 the pocket can have at most six points. Within a bounded pocket, attackers cannot have direct pairs to the real wall. Any unprotected attacker determines the only possible pocket. With none, a qualifying pocket must contain all but at most one point of $H$, so two distinct seeds suffice.

These [assumptions](SEARCH_RULES.md#board-terminals) concern the first cutoff, including play with a ko ban. A single cut-off neighbor may allow immediate recapture. The shared test assumes the attacker can complete the joint kill despite recaptures, repetition and the timing of connections. A failed test leaves the position open for the life checks.

### At most one eye

**X** is the predicate $\mathrm{AtMostOneEye}(C,C \cap I)$ used by [K1](#enclosed-targets). Count both vacancies and attackers in the size of the pocket $C$. A match bounds this pocket at one eye. K1 still requires the exterior test and the other enclosure conditions. A miss leaves this bound unknown.

Check the following shapes first. Degree counts neighbors inside $C$.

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

Only a sealed component can use this retry. Let $G_C = C \cap G$ be its surviving markers. Begin with the real wall $W_0 = W$, the full component $U_0 = C$ and no reserved points $S_0 = \varnothing$. The reachable area $U_i$ limits where to reserve connections. Only the set of unprotected attackers changes in the [eye test](#eye-potential).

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

Repeat until no further chain can join. When the resulting set of unprotected attackers differs from the direct attempt, repeat tests 1 and 2 with the original $C$, $I$ and $H$. Never discard part of the eye search space merely because a virtual connection separates it from the markers.

The intended defense against an invasion of a reserved pair is to answer at its partner. K4 responses take priority. Reservations never overlap and connections depend on earlier layers only. This argument leaves [history and the joint kill open](SEARCH_RULES.md#proof-status).

## Value shortcut

### Corner bent four

After revisit handling, with empty interval history and no ban, the solver assumes death for these five-point corner forms and their symmetries for either turn. Keep all first moves. The board remains open for trial play. The L lies entirely inside the move area and stops short of other corners. It must be a real pocket surrounded by defending stones and board edges.

- If all targets share the enclosing chain and no outside liberties or other playable vacancies remain, the original shortcut applies directly.
- Otherwise allow that specific pocket as an extra match for X in the [bounded pocket test](#sealed-components). Require the exterior eye checks and every other marked component to pass. This extension is experimental. Never use a pocket obtained by filling the wall boundary for this match. No shortcut applies to a ko ban or a nonempty interval history.

![Upper-left corner forms A, B and B′. A has unequal arms, B has equal arms and B′ leaves the corner empty.](images/corner-bent-four.svg)

Black attacks. Filling an end lets Black capture at the other. The vacant corner in B′ is suicidal for White. Black can wait for threats to expire. In `bent-001` Black passing yields death, `ab` ko and `da` life.
