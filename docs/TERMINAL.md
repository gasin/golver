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

```text
───────  board edge
○ ○ ● ● ○
○ ・ ● ○ ○
○ ○ ・ ○ ○
○ ○ ○ ○ ○
```

White is the target. After Black fills one vacancy, White captures four at the other. The remaining path can split into two eyes. Use the [pocket key](#pocket-table) regardless of outside liberties. A miss leaves other checks available. See [L1 and L2 obligations](SEARCH_RULES.md#proof-status).

## Enclosed targets

First evaluate eye potential with the actual wall. [Virtual walls](#virtual-walls) can extend that wall for this test. Use the [pocket table](#pocket-table) to bound the number of eyes inside an enclosed region.

### Eye potential

[Enclosed death](../crates/tsumego_core/src/solver/spec_engine/closed_dame.rs) assumes **K1** at the **first cutoff**. The test ignores turn, ko ban and resources. [Later histories can differ](SEARCH_RULES.md#why-history-matters). A potential eye can stay empty while the target connects to all its on-board neighbors. Include reachable capturable stones as future empty points. A false eye fails if connection requires filling it.

Use [geometry notation](SEARCH_RULES.md#geometry) and `Comp(U)` for connected components. With no survivors the caller declares death. Otherwise take the first surviving point `g` in row-major order. Require `G ⊆ T` and `L ⊆ M`.

```text
T = Reach(D, {g})                 target chain
L = E ∩ N(T)                      liberties
W = Reach(A, H_A ∪ N(E \ M))     attacking wall
I = A \ W                         other attackers
U = P ∖ (T ∪ W)
Q₀(C) = { p ∈ C ∖ N(W) | N({p}) ⊆ Reach((T ∪ C) ∖ {p}, T) }
J = ⋃ { C ∈ Comp(U) | C ⊆ M ∧ Q₀(C) = ∅ }
L′ = L ∖ J
S = ⋃ { C ∈ Comp(D ∖ T) | L′ ⊆ N(C) }    if L′ ≠ ∅, else ∅
V = T ∪ S                                  if S ⊆ M, else T
Lᵥ = E ∩ N(V)
```

Ignore closed eyeless regions only when comparing shared liberties. Keep all liberties in open or potentially eyed regions. Include a sharing chain once, without iterating, and retain its own liberties. Dame generation stays unchanged.

```text
F = { C ∈ Comp(P ∖ (V ∪ W)) | C ∩ N(V) ≠ ∅ }
B(C) = N(C) ∖ (C ∪ V)
K = { C ∈ F | B(C) = ∅ }                  internal pockets
R = ⋃ { C | C ∈ F ∖ K }                   exterior
Q = { p ∈ R ∖ N(W) | N({p}) ⊆ Reach((V ∪ R) ∖ {p}, V) }
```

Combine internal shapes and exterior eye potential only under all these conditions.

```text
∅ ≠ Lᵥ ⊆ M
V ∩ H_D = ∅
|K| ≤ 1
∀ C ∈ F, C ⊆ M
∀ C ∈ K, C ∩ D = ∅ ∧ AtMostOneEye(C, C ∩ I)
∀ C ∈ F ∖ K, C ∩ I ≠ ∅ ⇒ C ∩ Q = ∅
```

With one pocket require `Q = ∅` for death. With none require no nonadjacent pair in `Q`. An exterior containing removable attackers must remain eyeless after removal. The area condition excludes routes to external defenders since they touch an external liberty. If decomposition fails, revert to actual `T` and test the closed reachable exterior with no pocket. Neither moves nor shared board data change.

`AtMostOneEye(C,J)` accepts X2 or the following shapes, where `J` denotes attackers inside and `d` counts internal neighbors.

| Shape | Condition |
| --- | --- |
| One or two points | Always |
| Three points | Attacker at degree two |
| Four-cycle | Except exactly two opposite attackers |
| Four-point path (X1) | Exactly both middle points occupied by attackers |
| Degree sequence 1,1,1,3 | Attacker at the junction with at least two empty neighbors |

### Virtual walls

Use actual `T`, attacking wall `W₀`, `U₀ = Reach(T ∪ (M ∖ W₀), T)` and reservations `S₀ = ∅`. Closed means `N(Uᵢ) ⊆ M ∪ T ∪ Wᵢ`. Temporarily extend the wall for eye testing only.

**K4** runs once before paired connections in initially closed regions. Consider `p ∈ E ∩ M ∩ U₀ ∩ N(W₀)` surrounded on board by attackers. Prefer points touching multiple distinct non-wall chains, then single chains, in index order. Require an unreserved point and all adjacent non-wall chains still unassigned. In order of smallest touching stone index, reserve one distinct spare liberty per chain from unused `E ∩ M ∩ U₀` excluding `p`, lowest index first. Roll back the entire attempt on failure without backtracking. On success reserve `p`, add the chains, then update the wall, reservations and reachability before K2. Playing at `p` first would be suicide for defense. Filling a spare allows attack to connect at `p`.

**K2 and K3** scan remaining reachable attacking chains by index. Reserve the first two unused empty points touching both chain and current wall in `Uᵢ ∩ M`, skipping chains without a pair. For added chains `Jᵢ` and points `Lᵢ` update

```text
Wᵢ₊₁ = Wᵢ ∪ Jᵢ
Sᵢ₊₁ = Sᵢ ∪ Lᵢ
Uᵢ₊₁ = Reach(Uᵢ ∖ Jᵢ, T)
```

Repeat until no addition. Each addition consumes at least two points. Test for insufficient nonadjacent eyes. Originally open regions allow only one layer and require closure, insufficient eyes and all of the following for `R₁ = U₁ ∖ T`.

```text
U₁ = U₀ ∖ J₀
L₀ ⊆ R₁ ⊆ N(T)
|R₁ ∩ E ∩ N(W₁)| ≥ 2
```

Answer an invaded pair at its partner, prioritize K4 responses, otherwise connect any outstanding pair. Reservations never overlap and connections depend on earlier layers only. This local argument leaves [history and K1 open](SEARCH_RULES.md#proof-status).

### Pocket table

**X2** accepts listed pockets up to six points including attackers, excluding pockets touching opposite edges. Apply the same exterior test `Q`. [Build-time enumeration](../crates/tsumego_core/build.rs) groups connected shapes by translation, numbers points in row-major order and keys rows by internal adjacency. Bit `i` of a `u64` records the attacker mask `i`. Use central-board contact `d(p) < 4` and require success both with and without outside dame. Beyond the direct shapes this adds 18 shapes and 78 configurations up to symmetry, or 517 oriented configurations.

1. Defense moves first. Every vacancy must touch the target. Remove each defensive play from the pocket. Skip empty remainders and reject splits. Remove captured attackers and require the attack test for every reply. Also require it on the same pocket after filling outside dame.
2. With one vacancy, attack succeeds without outside dame. With dame, test defense with dame on the same pocket. Otherwise require a play leaving a liberty and passing the next defense test.

Defensive moves shrink the pocket and attacks reduce vacancies. Aggregating passes and outside fills, applying the central table at edges where defense may fail to connect, and preserving history remain open. See [oracle tests](../crates/tsumego_core/src/solver/spec_engine/closed_dame/pocket_oracle.rs).

### Corner bent four

After revisit handling, with empty interval history and no ban, the solver assumes death for these five-point corner forms and their symmetries for either turn and any resource stage. Keep all first moves. The shortcut does not mark a terminal board. All targets share one enclosing chain. The L lies entirely inside the area, stops short of other corners and leaves no external target liberties or other playable vacancies.

```text
A           B         B′
● ● ● ・ ○   ● ● ・ ○   ・ ● ・ ○
・ ○ ○ ○ ○   ● ○ ○ ○   ● ○ ○ ○
○ ○ ○ ○ ○   ・ ○ ○ ○   ・ ○ ○ ○
            ○ ○ ○ ○   ○ ○ ○ ○
```

Black attacks. Filling an end lets Black capture at the other. The vacant corner in B′ is suicidal for White. Black can wait for threats to expire. In `bent-001` Black passing yields death, `ab` ko and `da` life.
