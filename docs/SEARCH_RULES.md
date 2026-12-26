# Search rules and assumptions

These rules restrict moves or decide a value early. See [Search](SPEC_SEARCH.md) for ordering, revisits and value comparisons.

## What must be preserved

The [formal model](https://gasin.github.io/tsumego-spec/spec/formal-model.html) ends a board when all targets have been captured or at least one survivor is unconditionally alive. An earlier decision relying on alternating play needs a separate argument.

Let $h$ denote a legal history and its state, including ko ban, resources, revisits and the sequence used to value resources. Write $L(h)$ for the legal moves, $h \cdot a$ for the state after move $a$, $V(h)$ for the optimal value under the specification and $V_S(h)$ for the value under rule set $S$. Equality of established values includes all four ko components. It excludes budget exhaustion, line length and tie breaking.

| Output | Obligation |
| --- | --- |
| Whole problem | $V_S(h_0) = V(h_0)$ for every initial state |
| First moves at an open root, including after trial play | Enumerate all of $L(h)$, including pass. Apply each move without pruning and require $V_S(h \cdot a) = V(h \cdot a)$ for every established result |
| Early decision | At every first cutoff, return $V(h)$, even if the cutoff precedes revisit adjudication |

### First terminal position

Apply the same [board checks](TERMINAL.md#board-checks) at the initial position, after each trial move and inside search. Within a problem they depend only on the stones and surviving markers. Check them before adjudicating a revisit.

- Stop at the **first** terminal position. Return its value and a complete, empty first-move list, even at move zero. A trial prefix may end there. Reject any further move, including pass.
- When first moves are requested at an open position, evaluate all legal moves including pass. A move reaching a terminal child still appears with that child's value. Record [budget exhaustion](SPEC_SEARCH.md#output-and-budget) separately.
- A search shortcut that proves a value without declaring the board terminal leaves the displayed move list open. A win for either turn alone does not make every move optimal.

A board already terminal on first arrival cannot recur later on a valid path. A continuation that requires playing past that cutoff is outside the solver's contract. For a new rule, check the value at the **first** cutoff against the reference rules. Include histories through earlier open positions, especially when a hypothetical reply in the reference game could return to a *different* earlier position. See the [trapped atari counterexample](VERIFICATION.md#trapped-atari).

With downstream values fixed to the specification, restricting the original moves $M_0(h)$ to a nonempty subset $M_1(h)$ preserves the local optimum exactly when at least one best move remains.

```math
\begin{aligned}
&\varnothing \ne M_1(h) \subseteq M_0(h) \\[0pt]
&\exists a \in M_1(h),\ \forall b \in M_0(h), \\[0pt]
&\quad \begin{cases}
V(h \cdot a) \ge V(h \cdot b) & \text{defender to play} \\[0pt]
V(h \cdot a) \le V(h \cdot b) & \text{attacker to play}
\end{cases}
\end{aligned}
```

If this and the cutoff condition hold everywhere reached, backward induction on the finite tree suffices, assuming correct legality and revisit handling. Check combined restrictions against the actual sets at each step.

## Proof status

**Assumed** means the solver relies on preservation. **Open** means there is local evidence but the full argument with history is missing. Both categories have outstanding proof obligations.

| ID | Rule | Status | Open question |
| --- | --- | --- | --- |
| D1 | [Skip defensive dame](#defensive-dame) | Assumed | Does a preserving strategy exist after fixing each first move? |
| D2 | [Keep at most one attacking dame per defending chain](#attacking-dame) | Assumed | Can a wall play or a fixed order change revisits or ko values? |
| D3 | [Skip defensive fills in small pockets](#small-pockets) | Assumed | Can filling an eye or taking one stone affect ko or revisits? |
| R1 | [Skip disconnected regions](#external-walls-and-search-area) | Open | Remote play may affect board equality and pass consumption |
| R2 | [Skip attacks behind a possible wall extension](#one-move-wall-cuts) | Assumed | Can a play behind the cut give a better ko or revisit outcome? |
| R3 | [Skip defenses behind a possible wall extension](#defensive-wall-cuts) | Assumed | Can a move behind the cut change a later capture or repetition? |
| R4 | [Merge layouts behind a sealed wall](#sealed-layouts) | Assumed | Can changing hidden stones affect terminal checks or later ko comparisons under R1? |
| A1 | [Trapped atari with a history check](#trapped-atari) | Open | Does the local capture argument preserve the exact value with all history reductions and other early decisions enabled? |
| K1 | [Insufficient eye potential](TERMINAL.md#eye-potential) | Assumed | Can a capture or ko in an excluded region, seki or a revisit before virtual connection save the group? |
| K2 | [One layer of two-point connections](TERMINAL.md#virtual-walls) | Open | Check revisits before connection and K1 afterwards |
| K3 | [Multiple layers](TERMINAL.md#virtual-walls) in closed regions with distinct connection points | Open | Check intermediate life, revisits and resources as well as K1 and K2 |
| K4 | [Reserve an unplayable bridge](TERMINAL.md#virtual-walls) and spare liberties in a closed region | Open | Check life and revisits before connecting, including interactions with K1 and K3 |
| L1 | [Life after virtual connection](TERMINAL.md#independent-and-shared-eyes) through a shared two-point eye | Open | Can the defender answer every attack under alternating play? |
| L2 | [Local life in a four- to six-point pocket](TERMINAL.md#local-life) | Open | Check revisits while waiting outside and competing cutoffs |
| X1 | A [four-point path](TERMINAL.md#eye-potential) with attackers on both middle points gives at most one eye | Open | Verify K1 with end plays and passes |
| X2 | [Pocket table](TERMINAL.md#pocket-table) for up to six points plus K1 outside | Open | Check board edges, false eyes and exterior ko interfering with local replies |

[Corner bent four](TERMINAL.md#corner-bent-four) is a separate value shortcut at the start of a revisit interval. It leaves first moves available for comparison. Forms A, B and B′ apply to both turns and all resource stages. A previous pass may allow life by repetition. See [capture tests](VERIFICATION.md#x2-and-corner-bent-four).

### Trapped atari

**A1** can return death during a df-pn comparison on the defender’s turn after terminal and revisit checks. It leaves replay, the legal first-move list and board proofs unchanged.

1. All surviving markers belong to one real chain of at least two stones. Its sole liberty $q$ lies in the playing area.
2. Test an extension at $q$ even if banned. It must be suicide or leave the extended chain off the defending wall with exactly one liberty, inside the playing area.
3. No adjacent attacking chain outside the attacking wall has a sole playable liberty other than $q$.
4. Exclude a possible return on the defensive move. In the current revisit interval, inspect every earlier attacking turn with the same surviving markers, including the fixed trial prefix. Skip A1 if the board is identical (pass), or if the earlier board has exactly one extra defender, retains all current defenders and has a subset of the current attackers. Ignore bans and legality in this test so that doubtful cases continue through normal search.

The extension joins the target, so it cannot impose a single-stone ko ban on the capture. Other defenses leave $q$ open and cannot gain a liberty by capturing a neighbor. The remaining risk is that the game ends before the attacker can play. See the [counterexample and checks](VERIFICATION.md#trapped-atari).

**Open conjecture.** If a defense returns to a position where the attacker could already have taken the target, choosing that capture on the first visit might preserve the optimum at an unrestricted root. That choice can be fixed by a trial prefix or an individual first-move query. The solver keeps condition 4 even inside an optimal search and does not rely on this stronger conjecture.

### Why history matters

Black attacks the marked white stone. Only the top left two points are playable.

```sgf
(;SZ[3]PL[B]AB[ca][ab][bb][cb]AW[aa]TR[aa]XQ[aa][ba])
```

Black can capture at `ba` immediately. K1 returns death before enumerating either `ba` or pass. The CLI prints `value=Dead` with no `move` lines. In a comparison that disables the early decision and continues under the specification, repeated passes invalidate the pass resource on move two and the ko resource on move four. After Black passes on move five, White can pass to repeat and live. The same stones can therefore have different values under different histories.

## Geometry

Let $P$ be the board, $M \subseteq P$ the `XQ` area, $A$ and $D$ the attacking and defending stones in the current position, $E = P \setminus (A \cup D)$ the empty points and $G \subseteq D$ the surviving target representatives. Subscript $0$ denotes the initial position.

- $N(S)$ contains on-board orthogonal neighbors. The boundary is $\partial S = N(S) \setminus S$.
- $\mathrm{Reach}(U,S)$ floods through $U$ from $S \cap U$, including the seeds.
- Chains are maximal orthogonally connected components of one color. A defending chain meeting $G$ is a target chain.

### Multiple targets

Mark one stone per selected initial chain. After each move intersect the old markers with the new defending stones. Captures only remove markers. Reoccupation does not restore them. A merge preserves all markers until their common chain is captured. Position keys and revisit tests must distinguish surviving marker sets.

The defender needs **any** survivor. The attacker must eliminate **all** markers in one game. A strategy for each separate target can require incompatible replies to the same move. In the [four-chain regression](../crates/tsumego_core/src/solver/tsumego_spec/pruning_checks.rs), White can kill each target separately after `bc`, but the joint value is ko.

| Check | Scope with multiple markers |
| --- | --- |
| Capture and unconditional life | Death on an empty marker set. Life if any marked chain withstands unrestricted successive attacks |
| A1, K1–K4, X1–X2 and corner bent four | The real chain under test must contain **all** surviving markers before using the shape shortcut. This can hold after a merge |
| L1–L2 | A single marked chain can trigger the rule. Its conditions alone do not prove value preservation in a joint fight |
| D1 | Skip all defensive dame, including those on unmarked chains |
| D2 | Group dame by current defending chain, regardless of markers. A non-dame liberty next to the attacking wall suppresses dame only for chains it touches |
| D3 | Exactly one marker must remain, even if several markers now share a chain |
| R1 | Flood from all surviving markers. Distinct components can both contain targets |
| R2 | Keep a play reachable from any current marker after the proposed cut |
| R3 | A single hypothetical wall extension must separate the defense from every surviving marker |
| R4 | Retain every component containing a surviving marker or the current ko ban |

Losing a marker rules out returning to the previous state. Extending a marked chain also prevents return. Removing the new stone would require capturing that whole chain and losing a marker. This argument concerns history truncation only. It does not justify dropping a legal move. See [joint-target checks](VERIFICATION.md#multiple-targets) for the remaining limits.

### External walls and search area

External liberties are adjacent points in $E \setminus M$. For each color $S$ (either $A$ or $D$), let $H_S$ be the initial external stones and $W_S$ the current external stones. Both colors form the wall.

```math
\begin{aligned}
H_S &= \mathrm{Reach}(S_0,N(E_0 \setminus M)) \\[0pt]
W_S &= \mathrm{Reach}(S,H_S \cup N(E \setminus M))
\end{aligned}
```

**R1** recomputes the search area as walls grow. If there are external empty points, remove them and the walls from the traversable set $U$.

```math
\begin{aligned}
U &= P \setminus ((E \setminus M) \cup W_A \cup W_D) \\[0pt]
M_{\mathrm{search}} &= M \cap \mathrm{Reach}(U,G)
\end{aligned}
```

Otherwise use all of $M$. First-move enumeration always uses all of $M$ when the board is open for play.

### Order of application

At each open search node, start with R1. For attack apply D2 then R2. For defense apply D1 and D3 then R3. All these rules keep pass. At a displayed root [evaluate omitted legal moves separately](SPEC_SEARCH.md#all-first-moves-and-memory-limits), including after trial play.

R2 and R3 test a **possible** cut before a move. R4 changes the graph layout only **after** an irreversible attack. It cannot use a hypothetical wall.

### One-move wall cuts

When external empty points exist, **R2** starts with the attacking candidates left by R1 and D2. A remaining point $q$ can extend the attacking wall if it touches $W_A$ or an external empty point. Such a move has an external liberty and cannot be a ko recapture. Include the attacking chains it connects to the wall.

```math
\begin{aligned}
B_q &= \mathrm{Reach}((A \cap U) \cup \lbrace q\rbrace, \lbrace q\rbrace) \\[0pt]
U_q &= U \setminus B_q \\[0pt]
R_q &= \mathrm{Reach}(U_q,G)
\end{aligned}
```

Visit extensions in row-major order, skipping points already removed. At each step remove every remaining candidate outside $R_q$ except $q$ itself. If two extensions would cut each other off, the first survives their comparison. Use the original markers even if the move would capture a chain. Capturing a marker alone cannot exclude other plays. This test leaves all other mutable stones traversable.

If a later extension $r$ cuts off $q$, it also cuts off the points already excluded by $q$. Indeed, $R_r$ cannot meet $B_q$. Any attacking chain attached to $q$ either joins the new wall or still provides a path to $q$ if reached. Hence $R_r \subseteq R_q$.

R2 assumes at least one optimal attack remains. Geometric separation alone does not establish this for every history. The rule applies only to internal search, including value and line roots. First-move lists and trial moves retain all legal placements.

### Defensive wall cuts

**R3** applies on the defender’s turn only when the current ko ban is empty. This condition is independent of the availability of ko threats. With a ban, keep the candidates left by R1, D1 and D3.

For each remaining defense $p$, consider a different point $q$ where the attacker could extend the wall. Compute $R_q$ as in R2 on the board before $p$. The set $Q$ includes all such points, even those omitted as defensive moves. This is a geometric test. It does not simulate a capture by $p$ or recheck the extension on the resulting board.

```math
\begin{aligned}
Q &= E \cap M_{\mathrm{search}} \cap N(W_A \cup (E \setminus M)) \\[0pt]
\mathrm{skip}(p) &\iff \exists q \in Q \setminus \lbrace p\rbrace,\quad p \notin R_q
\end{aligned}
```

Each defense is tested independently. If two points cut each other off, both defenses can be omitted. R3 assumes the defender retains an optimal choice, possibly pass. The test does not establish that the defender can afford to pass in every history. Trial play and displayed first moves retain all legal placements.

### Sealed layouts

**R4** applies when the graph registers an irreversible attack with surviving markers, external empty points and no immediate terminal result. The move must reset the revisit interval unconditionally. Use the actual successor, with $K$ the singleton ko ban or the empty set.

```math
\begin{aligned}
O &= E \setminus M \\[0pt]
T &= P \setminus (W_A \cup O) \\[0pt]
J &= G \cup K \cup (T \setminus M) \cup N(O) \\[0pt]
Z &= T \setminus \mathrm{Reach}(T,J) \\[0pt]
(A',D') &= (A \cup Z,D \setminus Z)
\end{aligned}
```

Keep the turn, ban, markers and resource history unchanged. Unlike R1, the flood can cross defending walls. It protects both the target side and access to external air. Every component of $Z$ borders the attacking wall. Filling it makes different wall thicknesses share a [graph layout](SEARCH_DATA.md#layout-projection-after-a-wall-cut).

Assume that replacing the successor by this layout preserves its value under the remaining search rules, including terminal decisions and future revisits. Starting a fresh interval prevents a false match with an earlier board. It does not establish the assumption for later play. Never project the input or trial prefix.

### Dame regions

A maximal component $R$ of $E \cap M$ is a **dame region** if every point touches both the attacking wall and the same defending chain $C$, and these stones account for its entire on-board boundary.

```math
R \subseteq N(W_A) \cap N(C),
\qquad \partial R \subseteq W_A \cup C
```

All points in $R$ are dame. They are **target dame** if $C \cap G \ne \varnothing$. The same test applies at board edges. See [walls](../crates/tsumego_core/src/solver/spec_engine.rs) and [dame](../crates/tsumego_core/src/solver/spec_engine/defense_order.rs).

Write $\mathrm{Comp}(D)$ for all current defending chains. For each such chain $C$, let $D_C$ be the union of its dame regions intersected with the reduced search area. Test the whole component in $E \cap M$ before intersecting it with the search area. Markers do not affect this test.

### Small pockets

D3 applies only when $\lvert G\rvert = 1$. With multiple surviving markers the defender may fill a pocket or capture its intruder, even after the marked chains merge. Recheck the marker count after each capture.

For a single surviving marker, D3 skips defensive plays in $R \cap E$ for a maximal component $R$ of $P \setminus D$ satisfying the following conditions for one target chain $C$.

```math
R \subseteq M,\qquad 1 \le \lvert R\rvert \le 2,\qquad
\varnothing \ne \partial R \subseteq C
```

A board edge may enclose the pocket. An area boundary cannot. This covers one or two empty points and the capture of a single attacker next to one empty point. We assume an optimal reply survives after other restrictions.

### Defensive dame

Let $B = S \setminus \lbrace\mathrm{D1}\rbrace$. From $L_B(h)$, D1 removes defensive plays on the following points, even when the chain has no surviving marker.

```math
\bigcup_{C \in \mathrm{Comp}(D)} D_C
```

This applies with or without a ko threat. Pass remains available.

Assume that for each initial state the defender has a history-dependent strategy guaranteeing at least $V_B(h_0)$ against every legal attack without ever playing dame. Under this assumption the restricted value equals $V_B(h_0)$ because the strategy survives and fewer defensive choices cannot improve the optimum. At intermediate histories a target dame can be the sole best move. Preservation at the initial state alone does not justify using the rule after a fixed first move or trial prefix. Each such continuation needs the same guarantee.

### Attacking dame

For each defending chain $C$, including unmarked chains, find its non-dame liberties next to the attacking wall within the current search area.

```math
F_C = (E \cap M_{\mathrm{search}} \cap N(C) \cap N(W_A)) \setminus D_C
```

If $F_C$ is nonempty, D2 skips all of $D_C$ and passes every move in $F_C$ to R2. Otherwise it keeps the first point of $D_C$ in row-major order from the upper left, if any. Two disjoint dame regions touching the same chain cannot substitute for one another in $F_C$. A liberty shared by several chains can qualify for each of them.

Recompute the groups after each move. Separate dame regions on the same chain share one choice. When two chains connect, apply the test to the merged chain.

Starting without a ko ban, the banned point after a defensive capture cannot touch another attacker. Such a stone would have belonged to the captured chain and been taken too, contradicting a single-stone capture. Every point in $D_C$ or $F_C$ connects to the attacking wall and retains an external liberty. These plays are legal regardless of ko resource availability.

For $B = S \setminus \lbrace\mathrm{D2}\rbrace$, assume the attacker can guarantee at most $V_B(h_0)$ under both restrictions. This includes exact ko values and must also hold after a fixed first move or trial prefix. It does not require each wall play to be strictly better than each dame.

D1–D3 apply from the root in value and line modes. Trial moves and enumerated first moves use normal legality. Restrictions resume after each such move.

## Other stopping conditions

- Check capture, external liberties, survival under repeated attack, independent eyes, virtual connections and enclosed death as described in [board tests](TERMINAL.md). Repetition can decide a value or disable a resource.
- One immediate best terminal move suffices unless other outputs are required. After terminal and revisit checks, use a compatible [terminal proof](SPEC_SEARCH.md#terminal-proofs-and-caching) or a proven child. With both resources disabled on a complete graph, failure to force capture in finite play implies life.
- On defense, one move meeting the threshold proves the comparison. On attack, one move refuting it suffices. After a paid recapture, an immediate paid reply restoring the previous position can settle the comparison before candidate generation. If the displayed root is still open after board checks, evaluate each legal move separately.
- [Proof-number thresholds](SPEC_SEARCH.md#proof-number-search) suspend work on the same history and comparison. Only coincident bounds establish an exact value. Empty-history entries reuse compatible bounds and compose the resource prefix for ko.
