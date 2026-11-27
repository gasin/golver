import WaitTurns

/-!
Individual decisions on consecutive turns, with continuations allowed to
observe the full number of passes before a board exit. This semantics starts at
the compiled continuation tree; it does not equate distinct raw Go histories.
-/
namespace Golver.GameModel.WaitStrategies

open WaitComposition WaitTurns

/-- A policy at each side's own turns, followed by one continuation per
possible elapsed pass count and chosen branch. -/
def Policy : Tree α → Side → Type
  | .leaf _, _ => Unit
  | .node s l r, side =>
      RawDecision s side × (Nat → Policy l side) × (Nat → Policy r side)

/-- On the exiting side's own turn n (starting at zero), either 2n or 2n+1
individual passes have elapsed. At ordinary board nodes only index 0 is used. -/
def elapsed (s : Stage α) (mover : Side) (n : Nat) : Nat :=
  let offset (first : Side) := if first = mover then 0 else 1
  2 * n + match s with
    | .wait first _ | .onlyExit first _ _ => offset first
    | .board _ | .noExit _ => 0

private theorem elapsed_div_two (s : Stage α) (p : Side) (n : Nat) :
    elapsed s p n / 2 = n := by
  cases s <;> simp only [elapsed] <;> (try split) <;> omega

/-- Plays is defined by observed per-turn choices. In particular waiting forever
is an outcome of those choices, never an additional action a player can take. -/
def Plays : (g : Tree α) →
    Policy g .attack → Policy g .defense → End α → Prop
  | .leaf v, _, _, e => e = .terminal v
  | .node s l r, (i, il, ir), (j, jl, jr), e =>
      ∃ branch, RawBranch s i j branch ∧
        match branch with
        | .left n =>
          let k := elapsed s .attack n
          Plays l (il k) (jl k) e
        | .right n =>
          let k := elapsed s .defense n
          Plays r (ir k) (jr k) e
        | .forever f => e = .permanent f

/-- This translation depends only on this player's policy. Realizing a player's
first exit time may require deciding whether they will ever exit. -/
noncomputable def compress : (g : Tree α) →
    (side : Side) → Policy g side → g.Plan side
  | .leaf _, _, _ => ()
  | .node s l r, side, (i, il, ir) =>
      (compressDecision s side i,
        fun n => compress l side (il (elapsed s .attack n)),
        fun n => compress r side (ir (elapsed s .defense n)))

noncomputable def expand : (g : Tree α) →
    (side : Side) → g.Plan side → Policy g side
  | .leaf _, _, _ => ()
  | .node s l r, side, (i, il, ir) =>
      (expandDecision s side i,
        fun k => expand l side (il (k / 2)),
        fun k => expand r side (ir (k / 2)))

/-- Every compressed strategy can be implemented with actual per-turn choices,
including history-dependent continuations after different finite delays. -/
theorem compress_expand_plan (g : Tree α)
    (side : Side) (plan : g.Plan side) :
    compress g side (expand g side plan) = plan := by
  induction g with
  | leaf v => cases plan; rfl
  | node s l r hl hr =>
    rcases plan with ⟨i, il, ir⟩
    simp only [compress, expand, compress_expand, elapsed_div_two, hl, hr]
    rfl

/-- Simultaneously preserves the terminal/permanent distinction, the payoff,
and the player's ability to condition later play on the earlier pass count. -/
theorem plays_iff (g : Tree α)
    (a : Policy g .attack) (d : Policy g .defense) (e : End α) :
    Plays g a d e ↔ e = g.play (compress g .attack a) (compress g .defense d) := by
  induction g with
  | leaf v => rfl
  | node s l r hl hr =>
    rcases a with ⟨i, il, ir⟩
    rcases d with ⟨j, jl, jr⟩
    simp only [Plays, rawBranch_iff, exists_eq_left, compress, Tree.play]
    cases h : choose s (compressDecision s .attack i) (compressDecision s .defense j) with
    | left n => exact hl _ _
    | right n => exact hr _ _
    | forever f => rfl

/-- Replacing both compact plans by individual move policies preserves the full ending. -/
theorem plays_expanded_iff (g : Tree α)
    (a : g.Plan .attack) (d : g.Plan .defense) (e : End α) :
    Plays g (expand g .attack a) (expand g .defense d) e ↔ e = g.play a d := by
  rw [plays_iff, compress_expand_plan, compress_expand_plan]

theorem result_exists_unique (g : Tree α)
    (a : Policy g .attack) (d : Policy g .defense) :
    ∃ e, Plays g a d e ∧ ∀ e', Plays g a d e' → e' = e := by
  refine ⟨_, (plays_iff ..).2 rfl, fun e' he' => ?_⟩
  exact (plays_iff ..).1 he'

/-- The root's bilateral minimax bounds hold against arbitrary per-turn
opponents, not just opponents presented as stopping times. -/
theorem policy_saddle [LE α] [DecidableLE α] [Std.IsLinearPreorder α]
    (g : Tree α) :
    (∃ a : Policy g .attack, ∀ d e, Plays g a d e → e.pay ≤ g.value) ∧
    (∃ d : Policy g .defense, ∀ a e, Plays g a d e → g.value ≤ e.pay) := by
  obtain ⟨⟨i, hi⟩, ⟨j, hj⟩⟩ := g.saddle
  constructor
  · refine ⟨expand g .attack i, fun d e h => ?_⟩
    rw [(plays_iff ..).1 h, compress_expand_plan]
    exact hi _
  · refine ⟨expand g .defense j, fun a e h => ?_⟩
    rw [(plays_iff ..).1 h, compress_expand_plan]
    exact hj _

end Golver.GameModel.WaitStrategies
