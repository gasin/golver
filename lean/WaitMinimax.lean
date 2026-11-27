import GameModel

/-!
A wait is entered only after a clean pass pair. Once inside, each side can
take its own exit or pass. Each phase has a fixed exit value on the original
payoff scale. The payoff for an infinite run of passes is a separate parameter.
-/
namespace Golver.GameModel.WaitMinimax

/-- Number of own turns passed before taking the exit; `none` means never. -/
abbrev Stop := Option Nat

/-- Before the first board play there is one observable wait history for each
own-turn index. A pure policy can therefore be specified by `playAt n`. -/
def Represents (playAt : Nat → Bool) : Stop → Prop
  | none => ∀ n, playAt n = false
  | some n => playAt n = true ∧ ∀ k, k < n → playAt k = false

private theorem leastTrue (playAt : Nat → Bool) (n : Nat) :
    playAt n = true → ∃ m, Represents playAt (some m) := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    intro hn
    by_cases h : ∃ k, k < n ∧ playAt k = true
    · obtain ⟨k, hk, hplay⟩ := h
      exact ih k hk hplay
    · exact ⟨n, hn, by grind⟩

/-- Every pure wait/exit policy, even one that cannot be bounded in advance,
has a stopping time. This is a semantic (classical) dichotomy. -/
theorem policy_has_stop (playAt : Nat → Bool) : ∃ t : Stop, Represents playAt t := by
  by_cases h : ∃ n, playAt n = true
  · obtain ⟨n, hn⟩ := h
    obtain ⟨m, hm⟩ := leastTrue playAt n hn
    exact ⟨some m, hm⟩
  · exact ⟨none, by simp [Represents]; grind⟩

theorem stop_is_unique {playAt : Nat → Bool} {s t : Stop}
    (hs : Represents playAt s) (ht : Represents playAt t) : s = t := by
  cases s <;> cases t <;> simp [Represents] at * <;> grind

theorem every_stop_is_realizable (t : Stop) : ∃ playAt, Represents playAt t := by
  cases t with
  | none => exact ⟨fun _ => false, fun _ => rfl⟩
  | some n => exact ⟨fun k => decide (k = n), by simp [Represents]; omega⟩

inductive Exit where
  | attack | defense | forever
  deriving DecidableEq, Repr

/-- The player whose turn starts the wait has priority at equal stopping times. -/
def firstExit (turn : Side) : Stop → Stop → Exit
  | none, none => .forever
  | some _, none => .attack
  | none, some _ => .defense
  | some i, some j => match turn with
    | .attack => if i ≤ j then .attack else .defense
    | .defense => if j ≤ i then .defense else .attack

def payoff (a d f : α) : Exit → α
  | .attack => a
  | .defense => d
  | .forever => f

variable {α : Type u} [LE α] [DecidableLE α]

def lower (x y : α) := if x ≤ y then x else y
def upper (x y : α) := if x ≤ y then y else x

def value (turn : Side) (a d f : α) : α :=
  match turn with
  | .attack => lower a (upper d f)
  | .defense => upper d (lower a f)

/-- When both sides can exit, either can prevent the permanent payoff.
The equilibrium stays between their exit values, for every permanent payoff. -/
theorem between_exits [Std.IsLinearPreorder α] (turn : Side) (a d f : α) :
    lower a d ≤ value turn a d f ∧ value turn a d f ≤ upper a d := by
  cases turn <;> simp [value, lower, upper] <;> grind

/-- If each player prefers taking its own exit to letting the opponent take
theirs, the value of endless waiting cannot affect either starting phase. -/
theorem own_exit_preferred [Std.IsLinearPreorder α] (a d f : α) (order : a ≤ d) :
    value .attack a d f = a ∧
    (value .defense a d f ≤ d ∧ d ≤ value .defense a d f) := by
  constructor
  · simp [value, lower, upper]; grind
  · simp [value, lower, upper]; grind

/-- When each player prefers the other to exit, an extreme fallback selects
the corresponding endpoint, up to comparator ties. -/
theorem fallback_endpoints [Std.IsLinearPreorder α] (turn : Side) (a d low high : α)
    (order : d ≤ a) (below : low ≤ d) (above : a ≤ high) :
    (value turn a d low ≤ d ∧ d ≤ value turn a d low) ∧
    (value turn a d high ≤ a ∧ a ≤ value turn a d high) := by
  cases turn <;> simp [value, lower, upper] <;> grind

/-- Both players can guarantee their respective weak inequality against *any*
opponent stopping time, including an opponent who always passes. -/
theorem saddle [Std.IsLinearPreorder α] (turn : Side) (a d f : α) :
    (∃ atk : Stop, ∀ defn : Stop, payoff a d f (firstExit turn atk defn) ≤ value turn a d f) ∧
    (∃ defn : Stop, ∀ atk : Stop, value turn a d f ≤ payoff a d f (firstExit turn atk defn)) := by
  cases turn with
  | attack =>
    constructor
    · by_cases h : a ≤ upper d f
      · refine ⟨some 0, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, lower, h, Std.le_refl]
      · refine ⟨none, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, lower, h] <;> grind [upper]
    · by_cases h : d ≤ f
      · refine ⟨none, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, upper, h] <;> grind [lower]
      · refine ⟨some 0, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, upper, h, lower] <;> grind [payoff]
  | defense =>
    constructor
    · by_cases h : a ≤ f
      · refine ⟨some 0, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, lower, h, upper] <;> grind [payoff]
      · refine ⟨none, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, lower, h, upper] <;> grind
    · by_cases h : d ≤ lower a f
      · refine ⟨none, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, upper, h] <;> grind [lower]
      · refine ⟨some 0, ?_⟩
        intro t
        cases t <;> simp [firstExit, payoff, value, upper, h, Std.le_refl]

/-- An absent exit forces every own turn to be a pass. -/
def Admissible (exit : Option α) (plan : Stop) : Prop :=
  exit.isSome ∨ plan = none

private def restrictPlan (exit : Option α) (plan : Stop) : Stop :=
  if exit.isSome then plan else none

omit [LE α] [DecidableLE α] in
private theorem restrictPlan_admissible (exit : Option α) (plan : Stop) :
    Admissible exit (restrictPlan exit plan) := by
  cases exit <;> simp [Admissible, restrictPlan]

private theorem drop_attack (turn : Side) (i j : Stop) :
    firstExit turn i j = .attack ∨ firstExit turn none j = firstExit turn i j := by
  cases i <;> cases j <;> cases turn <;> simp [firstExit] <;> omega

private theorem drop_defense (turn : Side) (i j : Stop) :
    firstExit turn i j = .defense ∨ firstExit turn i none = firstExit turn i j := by
  cases i <;> cases j <;> cases turn <;> simp [firstExit] <;> omega

/-- Removing a fictitious attack which would pay the greatest value can only
help the minimizer. Removing a fictitious defense paying the least value can
only help the maximizer. In particular the guaranteeing policies below are legal. -/
theorem saddle_optional [Std.IsLinearPreorder α] (turn : Side) (attack defense : Option α)
    (f bot top : α) (hbot : ∀ x, bot ≤ x) (htop : ∀ x, x ≤ top) :
    (∃ i : Stop, Admissible attack i ∧ ∀ j : Stop, Admissible defense j →
      payoff (attack.getD top) (defense.getD bot) f (firstExit turn i j)
        ≤ value turn (attack.getD top) (defense.getD bot) f) ∧
    (∃ j : Stop, Admissible defense j ∧ ∀ i : Stop, Admissible attack i →
      value turn (attack.getD top) (defense.getD bot) f
        ≤ payoff (attack.getD top) (defense.getD bot) f (firstExit turn i j)) := by
  obtain ⟨⟨i, hi⟩, ⟨j, hj⟩⟩ := saddle turn (attack.getD top) (defense.getD bot) f
  constructor
  · refine ⟨restrictPlan attack i, restrictPlan_admissible .., fun k _ => ?_⟩
    apply Std.le_trans _ (hi k)
    cases attack with
    | some a => exact Std.le_refl _
    | none =>
      change payoff top _ f (firstExit turn none k) ≤ payoff top _ f (firstExit turn i k)
      rcases drop_attack turn i k with h | h
      · rw [h]; exact htop _
      · rw [h]; exact Std.le_refl _
  · refine ⟨restrictPlan defense j, restrictPlan_admissible .., fun k _ => ?_⟩
    apply Std.le_trans (hj k)
    cases defense with
    | some d => exact Std.le_refl _
    | none =>
      change payoff _ bot f (firstExit turn k j) ≤ payoff _ bot f (firstExit turn k none)
      rcases drop_defense turn k j with h | h
      · rw [h]; exact hbot _
      · rw [h]; exact Std.le_refl _

/-- Tied encodings of the same payoff need only form a total preorder. -/
theorem unique_up_to_tie [Std.IsLinearPreorder α] (turn : Side) (a d f v : α)
    (attacker : ∃ i : Stop, ∀ j : Stop, payoff a d f (firstExit turn i j) ≤ v)
    (defender : ∃ j : Stop, ∀ i : Stop, v ≤ payoff a d f (firstExit turn i j)) :
    v ≤ value turn a d f ∧ value turn a d f ≤ v := by
  obtain ⟨⟨i, hi⟩, ⟨j, hj⟩⟩ := saddle turn a d f
  obtain ⟨i', hi'⟩ := attacker
  obtain ⟨j', hj'⟩ := defender
  exact ⟨Std.le_trans (hj' i) (hi j'), Std.le_trans (hj i') (hi' j)⟩

/-- An independently specified bilateral guarantee has exactly this value. -/
theorem unique [Std.IsLinearOrder α] (turn : Side) (a d f v : α)
    (attacker : ∃ i : Stop, ∀ j : Stop, payoff a d f (firstExit turn i j) ≤ v)
    (defender : ∃ j : Stop, ∀ i : Stop, v ≤ payoff a d f (firstExit turn i j)) :
    v = value turn a d f := by
  obtain ⟨hv, hw⟩ := unique_up_to_tie turn a d f v attacker defender
  exact Std.le_antisymm hv hw

/-- Both phases have the same value here. Delaying once can preserve the
value even though always passing against an opponent who waits loses it. -/
example : value .attack (3 : Nat) 2 0 = 2 ∧ value .defense (3 : Nat) 2 0 = 2 ∧
    payoff (3 : Nat) 2 0 (firstExit .defense none (some 1)) = 2 ∧
    payoff (3 : Nat) 2 0 (firstExit .defense none none) = 0 := by decide

end Golver.GameModel.WaitMinimax
