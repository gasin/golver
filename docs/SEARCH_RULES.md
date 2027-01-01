# Search rules and assumptions

Classify a rule by what it changes. Its [proof status](#proof-status) is a separate question.

| Role | Question | Effect on a request for all first moves |
| --- | --- | --- |
| [Board terminal](#board-terminals) | Does play end here? | Return life or death and an empty list |
| [Move pruning](#move-pruning) | Which moves can the solver skip at an open node? | List every legal move and apply pruning inside the continuations |
| [Value shortcut](#value-shortcuts) | Can the solver determine the value while play remains open? | Still evaluate each legal move |
| [State reduction](#state-reduction) | Which information can the solver discard or share? | Preserve the result of each legal move |

If the board checks leave play open, [repetition](SPEC_SEARCH.md#repetition) ends play at the first repeated configuration. [Move ordering](SPEC_SEARCH.md#comparisons-and-ordering) changes which candidate search tries first.

## What must be preserved

The [v3 board model](https://gasin.github.io/tsumego-spec/v3/formal-model.html) ends a board when all targets have been captured or at least one survivor is unconditionally alive. An earlier decision relying on alternating play needs a separate argument.

Let $h$ denote a legal history and its state, including ko ban, resources, revisits and the sequence used to value resources. Write $L(h)$ for the legal moves, $h \cdot a$ for the state after move $a$, $V(h)$ for the optimal value under the specification and $V_S(h)$ for the value under rule set $S$. Equality of established values includes both U and μk. It excludes budget exhaustion, line length and tie breaking.

| Output | Obligation |
| --- | --- |
| Whole problem | $V_S(h_0) = V(h_0)$ for every initial state |
| First moves at an open root, including after trial play | Enumerate all of $L(h)$, including pass. Apply each move without pruning and require $V_S(h \cdot a) = V(h \cdot a)$ for every established result |
| Board terminal | At the first terminal position, return $V(h)$ even when the board check precedes revisit adjudication |

These are verification goals for comparison with the specification. [A1](#trapped-atari) and [L3](VERIFICATION.md#miai-before-a-revisit) each fail to preserve the reference value for a fixed history. Golver still applies the [first terminal position](#first-terminal-position) rule on those histories.

## Proof status

Each status applies to a specific claim about a rule. It describes the evidence for that claim. It does not enable or disable the rule.

| Status | Meaning |
| --- | --- |
| **Proven** | A linked proof covers the stated inputs, histories and outputs. |
| **Assumed** | A concrete argument supports the claim and the solver relies on it. A complete proof is missing. |
| **Experimental** | A specific gap casts doubt on the claim. No counterexample is known within its stated scope. |

When a counterexample refutes a claim, record the failing history and both outcomes alongside the rule. Rate only the narrower claim that remains. The [A1 example](VERIFICATION.md#trapped-atari) illustrates this distinction. No shortcut in the tables below currently has a complete proof.

### Board terminals

The specification covers capture and unconditional life. Golver also declares early death if every marked component passes A1 or K1 and early life with L1 through L3. K2 and K4 extend the attacking wall for K1. X checks whether an internal pocket can supply at most one eye. K1 sums the eye bounds across pockets in each sealed component.

| ID | Rule | Status | Remaining question or limitation |
| --- | --- | --- | --- |
| A1 | [Trapped atari](#trapped-atari) under optimal play from the initial position | Assumed | [Fixed trial prefix](VERIFICATION.md#trapped-atari) gives death where the reference gives life. |
| K1 | [Sealed components](TERMINAL.md#sealed-components), one or more chains | Experimental | Can a kill in one component interfere with an A1 or K1 kill in another? Can a captured defending stone become a needed eye? Can a recapture, ko or virtual connection change the pocket boundaries or prevent a joint kill? |
| K2 | [Two-point connections](TERMINAL.md#two-point-connections) in one or more layers | Assumed | Can life, a revisit or a resource change intervene before all connections are played? Does K1 hold afterwards? |
| K4 | [Reserve an unplayable bridge](TERMINAL.md#virtual-walls) and spare liberties in a closed region | Assumed | Check life and revisits before connecting, including interactions with K1 and K2 |
| X | [At most one eye](TERMINAL.md#at-most-one-eye) in a pocket of up to six points | Assumed | Can edge play, passes, false eyes or exterior ko invalidate the local responses? |
| K1 extension | [Required connections inside a pocket](TERMINAL.md#required-connections-inside-a-pocket) after X misses | Experimental | Must defense connect every rim stone, or can it sacrifice one and live? |
| L1 | [Life after virtual connection](TERMINAL.md#independent-and-shared-eyes) through a shared two-point eye | Assumed | Can the defender answer every attack under alternating play? |
| L2 | [Local life in a four- to six-point pocket](TERMINAL.md#local-life) | Assumed | Check revisits while waiting outside and competing cutoffs |
| L3 | [Miai for life](TERMINAL.md#miai-for-life) under optimal play from the initial position | Assumed | Two [fixed histories](VERIFICATION.md#miai-before-a-revisit) give life where the reference gives death. |

#### First terminal position

Apply the same [board checks](TERMINAL.md#board-checks) at the initial position, after each trial move and inside search. Within a problem they depend only on the stones and surviving markers. Check them before adjudicating a revisit.

- Stop at the **first** terminal position. Return its value and a complete, empty first-move list, even at move zero. A trial prefix may end there. Reject any further move, including pass.
- When first moves are requested at an open position, evaluate all legal moves including pass. A move reaching a terminal child still appears with that child's value. Record [budget exhaustion](SPEC_SEARCH.md#output-and-budget) separately.

A board already terminal on first arrival cannot recur later on a valid path. A continuation that requires playing past that cutoff is outside the solver's contract.

#### Classifying differences involving a revisit

| Observation | How to handle it |
| --- | --- |
| Golver accepts a move after a board terminal, lets a revisit override it, or continues past a revisit on an open board | A violation of the order of play. Check search, trial play and line reconstruction against the same history. |
| Disabling a board rule allows a later return to a different earlier position | This is a reference continuation only. Compare the values **at the first cutoff**. A different value refutes preservation for that history. Keep the board ruling in Golver and record both results. |
| A rule changes the value of a move at an earlier open position | Record the affected move and prefix. Compare the optimal move set and the optimum separately, including at the initial position. |

The [A1](VERIFICATION.md#trapped-atari) and [L3](VERIFICATION.md#miai-before-a-revisit) examples go in opposite directions. In each case the player who would lose on the revisit could have won immediately at the earlier visit. The fixed sequence chooses another move. This explains why the initial optimum can agree even when a continuation differs. It leaves the general claim about optimal play open. When replacing a rule, also compare against the existing Golver behavior. Changing the first cutoff changes which trial prefixes are accepted even if the optimum agrees.

#### Trapped atari

**A1** settles a marked component on the first board satisfying the [shape conditions](TERMINAL.md#trapped-atari). The rule applies to either turn regardless of ko ban, resources or history. It runs before revisit adjudication. A1 ends play only if every other marked component also passes A1 or K1.

**Assumed for the initial optimum.** If the attacker could have taken the target earlier, optimal play can choose that capture. We assume A1 preserves the value when both players are free to choose their moves from the initial position.

**Fixed histories.** The stronger claim that A1 preserves every continuation is false. In the [5×5 example](VERIFICATION.md#trapped-atari), a trial prefix fixes two missed captures. A1 ends play just before White can return to the initial position and live. The solver applies A1 even on this prefix.

#### Why history matters

Black attacks the marked white stone. Only the top left two points are playable.

```sgf
(;SZ[3]PL[B]AB[ca][ab][bb][cb]AW[aa]TR[aa]XQ[aa][ba])
```

Black can capture at `ba` immediately. K1 returns death before enumerating either `ba` or pass. The CLI prints `value=Dead` with no `move` lines. If the shortcut is disabled, the second consecutive pass at the root ends play by auxiliary adjudication under the v3 rules. For an example of history changing the legal continuations, compare the start of `KO-005` with the same board after two passes. The latter has no legal moves.

### Move pruning

At an open node these rules reduce the candidates for the optimum. The [order of application](#order-of-application) matters because a later rule can remove a witness retained by an earlier one.

| ID | Rule | Status | Remaining question or limitation |
| --- | --- | --- | --- |
| D1 | [Skip defensive dame](#defensive-dame) | Experimental | Does a preserving strategy exist after fixing each first move? |
| D2 | [Keep at most one attacking dame per defending chain](#attacking-dame) | Experimental | Can a wall play or a fixed order change revisits or ko values? |
| D3 | [Skip defensive fills in small pockets only with one surviving marker](#small-pockets) | Assumed | Can filling an eye or taking one stone affect ko or revisits? |
| D4 | [Single-exit wall replies](#hypothetical-wall-replies) | Experimental | Can an erased stone or dame fill improve the value through a revisit? |
| D5 | [Regional and distant wall replies](#hypothetical-wall-replies) | Experimental | Does the same argument hold when an attacking chain joins the wall? |
| R1 | [Skip disconnected regions](#external-walls-and-search-area) | Assumed | Remote play may affect board equality and pass consumption |
| R2 | [Skip attacks behind a possible wall extension](#one-move-wall-cuts) | Assumed | Can a play behind the cut give a better ko or revisit outcome? |
| R3 | [Skip defenses behind a possible wall extension](#defensive-wall-cuts) | Assumed | Can a move behind the cut change a later capture or repetition? |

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

### Value shortcuts

[Corner bent four](TERMINAL.md#corner-bent-four) (**Assumed**) gives death **after** revisit handling, regardless of the ko ban or length of the revisit interval. Forms A, B and B′ apply to both turns. The extension to a single pocket within a larger sealed position is experimental. The auxiliary game adjudicates a balanced pass loop before the shortcut applies. See [capture tests](VERIFICATION.md#corner-bent-four).

A compatible [terminal proof](SPEC_SEARCH.md#terminal-proofs-and-caching) or a winning child can also settle a value. The position stays open for trial play and first-move comparison. Individual moves can have different values.

A [comparison](SPEC_SEARCH.md#comparisons-and-ordering) can also stop with just a bound. For example, a paid reply that restores the preceding position can settle the current threshold. [Proof-number search](SPEC_SEARCH.md#proof-number-search) can suspend a branch for later work. Neither event declares a board terminal.

### State reduction

| ID | Rule | Status | Remaining question or limitation |
| --- | --- | --- | --- |
| R4 | [Merge layouts behind a sealed wall](#sealed-layouts) | Assumed | Can changing hidden stones affect terminal checks or later ko comparisons under R1? |

[History truncation](SPEC_SEARCH.md#terminal-proofs-and-caching) discards earlier visits when a return is impossible. R4 changes the stored layout after an irreversible attack. Each reduction needs its own argument for preserving future revisits and values.

## Geometry

Let $P$ be the board, $M \subseteq P$ the `XQ` area, $A$ and $D$ the attacking and defending stones in the current position, $E = P \setminus (A \cup D)$ the empty points and $G \subseteq D$ the surviving target representatives. Subscript $0$ denotes the initial position.

- $N(S)$ contains on-board orthogonal neighbors. The boundary is $\partial S = N(S) \setminus S$.
- $\mathrm{Reach}(U,S)$ floods through $U$ from $S \cap U$, including the seeds.
- Chains are maximal orthogonally connected components of one color. A defending chain meeting $G$ is a target chain.

### Multiple targets

Mark one stone per selected initial chain. After each move intersect the old markers with the new defending stones. Captures only remove markers. Reoccupation does not restore them. A merge preserves all markers until their common chain is captured. Position keys and revisit tests must distinguish surviving marker sets.

The defender needs **any** survivor. The attacker must eliminate **all** markers in one game. A strategy for each separate target can require incompatible replies to the same move. In the [four-chain regression](../crates/tsumego_core/src/solver/tsumego_spec/pruning_checks.rs), White can kill each target separately after `bc`, but the joint value is ko.

| Role | Check | Scope with multiple markers |
| --- | --- | --- |
| Board terminal | Capture and unconditional life | Death on an empty marker set. Life if any marked chain withstands repeated attacks. Check each merged chain once and simulate supporting captures only within its real component |
| Board terminal | A1 | The real chain must contain all surviving markers in its [component](TERMINAL.md#sealed-components). Only the actual attacking wall separates components |
| Board terminal | K1 and X | Every marked component still open after A1 must pass. Only a chain carrying all local markers can extend the [test area](TERMINAL.md#sealed-components) outside `XQ`. Several defending chains may bound one pocket. Reserve K4 and K2 connections jointly per component |
| Board terminal | L1–L3 | A single marked chain can trigger the rule. Its conditions alone do not prove value preservation in a joint fight |
| Value shortcut | Corner bent four | Allow one matching pocket in the shared eye test after revisit handling, even with a ko ban or earlier moves. Every marked component must pass |
| Move pruning | D1 | Test dame point by point for every defending chain, including unmarked chains |
| Move pruning | D2 | Use the same point test as D1. Group dame by current defending chain. A non-dame liberty next to the attacking wall suppresses dame only for chains it touches |
| Move pruning | D3 | Exactly one marker must remain. Merging chains preserves all their markers |
| Move pruning | D4, D5 | Never prune a defense that joins a marked chain under these rules |
| Move pruning | R1 | Flood from all surviving markers. Distinct components can both contain targets |
| Move pruning | R2 | Keep a play reachable from any current marker after the proposed cut |
| Move pruning | R3 | A single hypothetical wall extension must separate the defense from every surviving marker |
| State reduction | R4 | Retain every component containing a surviving marker or the current ko ban |

Losing a marker rules out returning to the previous state. Extending a marked chain also prevents return. Removing the new stone would require capturing that whole chain and losing a marker. This argument concerns history truncation only. It does not justify dropping a legal move. See [joint-target checks](VERIFICATION.md#multiple-targets) for the remaining limits.

## Move pruning rules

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

The wall keeps moves in a disconnected region from directly affecting the target. R1 assumes that omitting those moves preserves the optimal value even when they change the timing of a revisit or pass consumption.

### Order of application

At each open search node, start with R1. For attack apply D2 then R2. For defense apply D1 and D3, then R3, D4 and D5 when the ko ban is empty. All these rules keep pass. At a displayed root [evaluate omitted legal moves separately](SPEC_SEARCH.md#all-first-moves-and-memory-limits), including after trial play.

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

### Dame regions

D1 and D2 classify points for every current defending chain, independent of the number and location of target markers. D5 alone requires a complete dame region on a hypothetical board.

A maximal component $R$ of $E \cap M$ is a **dame region** if every point touches both the attacking wall and the same defending chain $C$, and these stones account for its entire on-board boundary.

```math
R \subseteq N(W_A) \cap N(C),
\qquad \partial R \subseteq W_A \cup C
```

Write $\mathrm{Comp}(D)$ for the current defending chains. For each such chain $C$, test **dame** point by point. Let $P_C$ contain its empty liberties in the move area adjacent to the attacking wall.

```math
P_C = E \cap M \cap N(C) \cap N(W_A),\qquad
D_C = M_{\mathrm{search}} \cap
\lbrace p \in P_C \mid N(\lbrace p\rbrace) \subseteq C \cup W_A \cup P_C \rbrace
```

Use all of $P_C$ when checking neighbors, even if a neighbor fails the final test. Only on-board neighbors count. Apply the search area restriction last. The test includes whole dame regions and can also classify just part of an open region.

D1 and D2 are experimental. An omitted point can share a component with an eye candidate. Never discard the entire component in a terminal test on that basis.

### Small pockets

On the defender’s turn, **D3 requires exactly one surviving target marker** ($\lvert G\rvert = 1$). Each initial target chain carries one marker. Joining chains preserves their markers.

| Position | Surviving markers | Apply D3 if the pocket qualifies? |
| --- | --- | --- |
| One initial target chain, still present | 1 | Yes |
| Two or more marked chains remain separate | 2 or more | No |
| All remaining marked chains have joined into one chain | 2 or more | No |
| Captures have left just one marker | 1 | Yes |

Trial play and the first-move list always allow legal fills and captures, including after a trial sequence. Recheck D3 when searching the continuation.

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

Assume that for each initial state the defender has a history-dependent strategy guaranteeing at least $V_B(h_0)$ against every legal attack without ever playing dame. Under this assumption the restricted value equals $V_B(h_0)$ because the strategy survives and fewer defensive choices cannot improve the optimum. This argument concerns the initial optimum. A target dame can be the sole best move at an intermediate history. For a displayed first move or a fixed trial sequence, check the guarantee again from that exact history, including its resource balance. Listing every legal move alone cannot guarantee its reported value.

### Hypothetical wall replies

D4 and D5 run after R3 only on defense with an empty ko ban, regardless of how many targets remain. Both are enabled
by default and keep pass, legal replay and displayed first moves. See the
[benchmark comparison](benchmarks/wall-dame.md) for the measured tradeoffs.

For a defensive play x, consider an attacking reply y in the R1 domain
touching the existing attacking wall. Require that x captures nothing and
joins no marked chain. The reply must preserve all original defenders.

- **D4** (`tsumego_core/wall-dame`) requires y to be the only empty neighbor
  of x. The reply either removes x alone or leaves a stone that would be
  a defensive dame fill if the attacker played y first.
- **D5** (`tsumego_core/wall-dame-areas`, includes D4) also considers connected
  areas and places far from y. Extend the wall through every attacker joined
  by y. Test the affected unmarked chains using the [whole-region test](#dame-regions). The point test alone is insufficient.
  Require a surviving liberty after the fill.

In the dame case, swapping x and y preserves the stones. An adjacent attacker
that becomes permanent through y still has y as a liberty when x is played.
This board comparison does not establish that another defensive move preserves
the optimum at the original history. The exchange can change future repetition,
ko and pass outcomes. Compare exact values with the features disabled, including
all legal first moves and fixed prefixes.

### Attacking dame

For each defending chain $C$, including unmarked chains, find its non-dame liberties next to the attacking wall within the current search area.

```math
F_C = (E \cap M_{\mathrm{search}} \cap N(C) \cap N(W_A)) \setminus D_C
```

If $F_C$ is nonempty, D2 skips all of $D_C$ and passes every move in $F_C$ to R2. Otherwise it keeps the first point of $D_C$ in row-major order from the upper left, if any. No point in $D_C$ can count as an alternative in $F_C$. A liberty shared by several chains can qualify for each of them.

Recompute the groups after each move. All dame points on the same chain share one choice. When two chains connect, apply the test to the merged chain.

Starting without a ko ban, the banned point after a defensive capture cannot touch another attacker. Such a stone would have belonged to the captured chain and been taken too, contradicting a single-stone capture. Every point in $D_C$ or $F_C$ connects to the attacking wall and retains an external liberty. These plays are legal regardless of ko resource availability.

For $B = S \setminus \lbrace\mathrm{D2}\rbrace$, require the search with D2 followed by R2 to return $V_B(h_0)$ exactly at the initial position. After a fixed first move or trial sequence, compare both searches from that same history. Removing a dame can also remove a wall extension that R2 would use to exclude a different move. Compare the resulting values in both directions, including all ko components. The claim does not require every wall play to outrank every dame.

D1–D3 apply from the root in value and line modes. Trial moves and enumerated first moves use normal legality. Restrictions resume after each such move.

## Sealed layouts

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
