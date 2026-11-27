import WaitMinimax

/-!
Composition of the proposed wait rule on a finite continuation tree. Leaves and
permanent waits may have different payoffs. A wait can admit board exits for
both sides, one side, or neither. Board decision nodes allow several choices for
a side. Each available exit may lead to any number of further wait nodes.
-/
namespace Golver.GameModel.WaitComposition

open WaitMinimax

inductive Stage (α : Type u) where
  | board (turn : Side)
  | wait (turn : Side) (permanent : α)
  /-- Only one side has a board exit. Keep the starting turn to recover the
  number of individual passes that precede an exit. -/
  | onlyExit (first side : Side) (permanent : α)
  | noExit (permanent : α)

/-- At board nodes the moving side chooses a child. During a wait each side
specifies when to take its own board exit on its successive turns. -/
def Decision : Stage α → Side → Type
  | .board .attack, .attack | .board .defense, .defense => Bool
  | .board .attack, .defense | .board .defense, .attack => Unit
  | .wait _ _, _ => Stop
  | .onlyExit _ .attack _, .attack | .onlyExit _ .defense _, .defense => Stop
  | .onlyExit _ .attack _, .defense | .onlyExit _ .defense _, .attack => Unit
  | .noExit _, _ => Unit

inductive Branch (α : Type u) where
  | left (round : Nat)
  | right (round : Nat)
  | forever (permanent : α)

def choose : (stage : Stage α) → Decision stage .attack → Decision stage .defense → Branch α
  | .board .attack, true, _ | .board .defense, _, true => .left 0
  | .board .attack, false, _ | .board .defense, _, false => .right 0
  | .wait turn f, i, j =>
      match firstExit turn i j with
      | .attack => .left (i.getD 0)
      | .defense => .right (j.getD 0)
      | .forever => .forever f
  | .onlyExit _ .attack _, some n, _ => .left n
  | .onlyExit _ .defense _, _, some n => .right n
  | .onlyExit _ .attack f, none, _ | .onlyExit _ .defense f, _, none => .forever f
  | .noExit f, _, _ => .forever f

def Branch.pay (l r : α) : Branch α → α
  | .left _ => l
  | .right _ => r
  | .forever f => f

variable [LE α] [DecidableLE α]

def Stage.value (s : Stage α) (l r : α) : α :=
  match s with
  | .board .attack => lower l r
  | .board .defense => upper l r
  | .wait turn f => WaitMinimax.value turn l r f
  | .onlyExit _ .attack f => lower l f
  | .onlyExit _ .defense f => upper r f
  | .noExit f => f

private theorem local_saddle [Std.IsLinearPreorder α] (s : Stage α) (l r : α) :
    (∃ i : Decision s .attack, ∀ j, (choose s i j).pay l r ≤ s.value l r) ∧
    (∃ j : Decision s .defense, ∀ i, s.value l r ≤ (choose s i j).pay l r) := by
  cases s with
  | board turn =>
    cases turn with
    | attack =>
      constructor
      · by_cases h : l ≤ r
        · exact ⟨true, fun _ => by simp [choose, Branch.pay, Stage.value, lower, h, Std.le_refl]⟩
        · exact ⟨false, fun _ => by simp [choose, Branch.pay, Stage.value, lower, h, Std.le_refl]⟩
      · refine ⟨(), fun i => ?_⟩
        cases i <;> simp [choose, Branch.pay, Stage.value, lower] <;> grind
    | defense =>
      constructor
      · refine ⟨(), fun j => ?_⟩
        cases j <;> simp [choose, Branch.pay, Stage.value, upper] <;> grind
      · by_cases h : l ≤ r
        · exact ⟨false, fun _ => by simp [choose, Branch.pay, Stage.value, upper, h, Std.le_refl]⟩
        · exact ⟨true, fun _ => by simp [choose, Branch.pay, Stage.value, upper, h, Std.le_refl]⟩
  | wait turn f =>
    have pay (i j : Stop) : (choose (.wait turn f) i j).pay l r =
        payoff l r f (firstExit turn i j) := by
      cases h : firstExit turn i j <;> simp [choose, h, Branch.pay, payoff]
    obtain ⟨⟨i, hi⟩, ⟨j, hj⟩⟩ := WaitMinimax.saddle turn l r f
    exact ⟨⟨i, fun t => (pay i t) ▸ hi t⟩, ⟨j, fun t => (pay t j) ▸ hj t⟩⟩
  | onlyExit _ side f =>
    cases side with
    | attack =>
      constructor
      · by_cases h : l ≤ f
        · exact ⟨some 0, fun _ => by simp [choose, Branch.pay, Stage.value, lower, h, Std.le_refl]⟩
        · exact ⟨none, fun _ => by simp [choose, Branch.pay, Stage.value, lower, h, Std.le_refl]⟩
      · refine ⟨(), fun i => ?_⟩
        cases i <;> simp [choose, Branch.pay, Stage.value, lower] <;> grind
    | defense =>
      constructor
      · refine ⟨(), fun j => ?_⟩
        cases j <;> simp [choose, Branch.pay, Stage.value, upper] <;> grind
      · by_cases h : r ≤ f
        · exact ⟨none, fun _ => by simp [choose, Branch.pay, Stage.value, upper, h, Std.le_refl]⟩
        · exact ⟨some 0, fun _ => by simp [choose, Branch.pay, Stage.value, upper, h, Std.le_refl]⟩
  | noExit f => exact ⟨⟨(), fun _ => Std.le_refl f⟩, ⟨(), fun _ => Std.le_refl f⟩⟩

inductive Tree (α : Type u) where
  | leaf (v : α)
  | node (s : Stage α) (l r : Tree α)

/-- A continuation can use the observed number of rounds before the exit.
It does not observe the other player's unrealized plan to stop in the future. -/
def Tree.Plan : Tree α → Side → Type
  | .leaf _, _ => Unit
  | .node s l r, player =>
      Decision s player × (Nat → l.Plan player) × (Nat → r.Plan player)

inductive End (α : Type u) where
  | terminal (v : α)
  | permanent (v : α)
  deriving DecidableEq, Repr

def End.pay : End α → α
  | .terminal v | .permanent v => v

def Tree.play : (g : Tree α) → g.Plan .attack → g.Plan .defense → End α
  | .leaf v, _, _ => .terminal v
  | .node s l r, (i, il, ir), (j, jl, jr) =>
      match choose s i j with
      | .left n => l.play (il n) (jl n)
      | .right n => r.play (ir n) (jr n)
      | .forever f => .permanent f

def Tree.value : Tree α → α
  | .leaf v => v
  | .node s l r => s.value l.value r.value

omit [LE α] [DecidableLE α] in
/-- A permanently waiting pair ends at the current node, independently of
the policies or payoffs deeper in either exit. -/
theorem play_permanent (turn : Side) (f : α) (l r : Tree α)
    (il : Nat → l.Plan .attack) (jl : Nat → l.Plan .defense)
    (ir : Nat → r.Plan .attack) (jr : Nat → r.Plan .defense) :
    (Tree.node (.wait turn f) l r).play (none, il, ir) (none, jl, jr) = .permanent f := by
  cases turn <;> rfl

omit [LE α] [DecidableLE α] in
/-- With no board exit, all legal pairs of strategies reach the permanent
payoff. Neither side can select one of the unused children. -/
theorem play_no_exit (f : α) (l r : Tree α)
    (i : (Tree.node (.noExit f) l r).Plan .attack)
    (j : (Tree.node (.noExit f) l r).Plan .defense) :
    (Tree.node (.noExit f) l r).play i j = .permanent f := by
  rcases i with ⟨_, _, _⟩
  rcases j with ⟨_, _, _⟩
  rfl

/-- Strategies for the entire tree guarantee the recursively assigned value
against all opponents, including ones who choose later actions using earlier
exit timings. Each permanent-wait payoff is local to its node. -/
theorem Tree.saddle [Std.IsLinearPreorder α] (g : Tree α) :
    (∃ i : g.Plan .attack, ∀ j, (g.play i j).pay ≤ g.value) ∧
    (∃ j : g.Plan .defense, ∀ i, g.value ≤ (g.play i j).pay) := by
  induction g with
  | leaf v => exact ⟨⟨(), fun _ => Std.le_refl v⟩, ⟨(), fun _ => Std.le_refl v⟩⟩
  | node s l r hl hr =>
    obtain ⟨⟨il, hil⟩, ⟨jl, hjl⟩⟩ := hl
    obtain ⟨⟨ir, hir⟩, ⟨jr, hjr⟩⟩ := hr
    obtain ⟨⟨i, hi⟩, ⟨j, hj⟩⟩ := local_saddle s l.value r.value
    constructor
    · refine ⟨(i, fun _ => il, fun _ => ir), ?_⟩
      rintro ⟨other, ol, or'⟩
      specialize hi other
      cases h : choose s i other with
      | left n =>
        have upperBound : l.value ≤ s.value l.value r.value := by simpa [h, Branch.pay] using hi
        simpa [Tree.play, Tree.value, h] using Std.le_trans (hil (ol n)) upperBound
      | right n =>
        have upperBound : r.value ≤ s.value l.value r.value := by simpa [h, Branch.pay] using hi
        simpa [Tree.play, Tree.value, h] using Std.le_trans (hir (or' n)) upperBound
      | forever f => simpa [Tree.play, Tree.value, End.pay, h, Branch.pay] using hi
    · refine ⟨(j, fun _ => jl, fun _ => jr), ?_⟩
      rintro ⟨other, ol, or'⟩
      specialize hj other
      cases h : choose s other j with
      | left n =>
        have lowerBound : s.value l.value r.value ≤ l.value := by simpa [h, Branch.pay] using hj
        simpa [Tree.play, Tree.value, h] using Std.le_trans lowerBound (hjl (ol n))
      | right n =>
        have lowerBound : s.value l.value r.value ≤ r.value := by simpa [h, Branch.pay] using hj
        simpa [Tree.play, Tree.value, h] using Std.le_trans lowerBound (hjr (or' n))
      | forever f => simpa [Tree.play, Tree.value, End.pay, h, Branch.pay] using hj

/-- Even when different encoded Ko values compare equal, the two guarantees
determine exactly one comparison class. -/
theorem Tree.unique_up_to_tie [Std.IsLinearPreorder α] (g : Tree α) (v : α)
    (upperBound : ∃ i : g.Plan .attack, ∀ j, (g.play i j).pay ≤ v)
    (lowerBound : ∃ j : g.Plan .defense, ∀ i, v ≤ (g.play i j).pay) :
    v ≤ g.value ∧ g.value ≤ v := by
  obtain ⟨⟨i, hi⟩, ⟨j, hj⟩⟩ := g.saddle
  obtain ⟨i', hi'⟩ := upperBound
  obtain ⟨j', hj'⟩ := lowerBound
  exact ⟨Std.le_trans (hj' i) (hi j'), Std.le_trans (hj i') (hi' j)⟩

omit [LE α] [DecidableLE α] in
/-- A finite exit after arbitrarily many passed pairs can enter an inner wait.
If both stay forever there, the payoff belongs to the inner node. -/
theorem play_inner_permanent (turn innerTurn : Side) (outerF innerF : α)
    (l r other : Tree α) (round : Nat) (ol : Nat → other.Plan .attack) (or' : Nat → other.Plan .defense)
    (il : Nat → l.Plan .attack) (jl : Nat → l.Plan .defense)
    (ir : Nat → r.Plan .attack) (jr : Nat → r.Plan .defense) :
    let inner := Tree.node (.wait innerTurn innerF) l r
    (Tree.node (.wait turn outerF) inner other).play
      (some round, fun _ => (none, il, ir), ol)
      (none, fun _ => (none, jl, jr), or') = .permanent innerF := by
  cases turn <;> cases innerTurn <;> rfl

/-- The same outer fallback can give different root values when the fallback of a
reachable later wait changes. -/
private def nestedExample (innerF : Nat) : Tree Nat :=
  .node (.wait .attack 0)
    (.node (.wait .defense innerF) (.leaf 3) (.leaf 0)) (.leaf 3)

example : (nestedExample 1).value = 1 ∧ (nestedExample 2).value = 2 := by decide

-- With a fallback of 0, a board exit of value 1 is enough for the defender
-- to improve the result. Giving only the attacker an exit of value 1 leaves 0.
example :
    (Tree.node (.onlyExit .attack .defense (0 : Nat)) (.leaf 2) (.leaf 1)).value = 1 ∧
    (Tree.node (.onlyExit .defense .attack (0 : Nat)) (.leaf 1) (.leaf 2)).value = 0 := by decide

def Stage.mapFallback (update : α → α) : Stage α → Stage α
  | .board s => .board s
  | .wait s f => .wait s (update f)
  | .onlyExit first side f => .onlyExit first side (update f)
  | .noExit f => .noExit (update f)

/-- Reassign permanent payoffs without changing leaves or available board
moves. The public path is given from the root, with false for left and true for
right. Each wait node can receive an independently chosen fallback. -/
def Tree.mapFallbacks (g : Tree α) (update : List Bool → α → α) : Tree α :=
  match g with
  | .leaf v => .leaf v
  | .node s l r => .node (s.mapFallback (update []))
      (l.mapFallbacks (fun path => update (false :: path)))
      (r.mapFallbacks (fun path => update (true :: path)))

omit [LE α] [DecidableLE α] in
@[simp] theorem Tree.mapFallbacks_identity (g : Tree α) :
    g.mapFallbacks (fun _ v => v) = g := by
  induction g with
  | leaf v => rfl
  | node s l r hl hr => cases s <;> simp [Tree.mapFallbacks, Stage.mapFallback, hl, hr]

theorem lower_mono [Std.IsLinearPreorder α] {a b c d : α} (hac : a ≤ c) (hbd : b ≤ d) :
    lower a b ≤ lower c d := by grind [lower]

theorem upper_mono [Std.IsLinearPreorder α] {a b c d : α} (hac : a ≤ c) (hbd : b ≤ d) :
    upper a b ≤ upper c d := by grind [upper]

private theorem Stage.mapFallback_mono [Std.IsLinearPreorder α] (s : Stage α)
    {p q : α → α} {l l' r r' : α} (hf : ∀ v, p v ≤ q v) (hl : l ≤ l') (hr : r ≤ r') :
    (s.mapFallback p).value l r ≤ (s.mapFallback q).value l' r' := by
  cases s with
  | board turn => cases turn with
    | attack => exact lower_mono hl hr
    | defense => exact upper_mono hl hr
  | wait turn f => cases turn with
    | attack => exact lower_mono hl (upper_mono hr (hf f))
    | defense => exact upper_mono hr (lower_mono hl (hf f))
  | onlyExit _ side f => cases side with
    | attack => exact lower_mono hl (hf f)
    | defense => exact upper_mono hr (hf f)
  | noExit f => exact hf f

/-- Pointwise increases of any subset of the permanent payoffs cannot
decrease the root value. -/
theorem Tree.mapFallbacks_mono [Std.IsLinearPreorder α] (g : Tree α)
    (p q : List Bool → α → α) (h : ∀ path v, p path v ≤ q path v) :
    (g.mapFallbacks p).value ≤ (g.mapFallbacks q).value := by
  induction g generalizing p q with
  | leaf v => exact Std.le_refl v
  | node s l r hl hr =>
    exact s.mapFallback_mono (h []) (hl _ _ (fun path => h (false :: path)))
      (hr _ _ (fun path => h (true :: path)))

def Tree.uniformFallback (g : Tree α) (v : α) := g.mapFallbacks (fun _ _ => v)

/-- Only the fallback values need to lie between the two limits. The leaves
keep their original values and need not use either limit. -/
theorem Tree.fallback_sandwich [Std.IsLinearPreorder α] (g : Tree α) (lo hi : α)
    (update : List Bool → α → α) (bounds : ∀ path v, lo ≤ update path v ∧ update path v ≤ hi) :
    (g.uniformFallback lo).value ≤ (g.mapFallbacks update).value ∧
    (g.mapFallbacks update).value ≤ (g.uniformFallback hi).value :=
  ⟨g.mapFallbacks_mono _ _ (fun path v => (bounds path v).1),
   g.mapFallbacks_mono _ _ (fun path v => (bounds path v).2)⟩

/-- With lower and upper endpoints for the entire payoff order, the two
uniform assignments also bound the original tree with its own fallbacks. -/
theorem Tree.original_fallback_sandwich [Std.IsLinearPreorder α] (g : Tree α) (lo hi : α)
    (bounds : ∀ v, lo ≤ v ∧ v ≤ hi) :
    (g.uniformFallback lo).value ≤ g.value ∧ g.value ≤ (g.uniformFallback hi).value := by
  simpa only [Tree.mapFallbacks_identity] using
    g.fallback_sandwich lo hi (fun _ v => v) (fun _ v => bounds v)

/-- The extremes tie exactly when every allowed assignment, including mixed
assignments at nested waits, gives a root value tied with the lower extreme. -/
theorem Tree.fallback_invariant_iff [Std.IsLinearPreorder α] (g : Tree α) (lo hi : α)
    (h : lo ≤ hi) :
    ((g.uniformFallback lo).value ≤ (g.uniformFallback hi).value ∧
      (g.uniformFallback hi).value ≤ (g.uniformFallback lo).value) ↔
    ∀ update : List Bool → α → α, (∀ path v, lo ≤ update path v ∧ update path v ≤ hi) →
      (g.uniformFallback lo).value ≤ (g.mapFallbacks update).value ∧
      (g.mapFallbacks update).value ≤ (g.uniformFallback lo).value := by
  constructor
  · intro extremes update bounds
    obtain ⟨lowerBound, upperBound⟩ := g.fallback_sandwich lo hi update bounds
    exact ⟨lowerBound, Std.le_trans upperBound extremes.2⟩
  · intro all
    exact all (fun _ _ => hi) (fun _ _ => ⟨h, Std.le_refl hi⟩)

end Golver.GameModel.WaitComposition
