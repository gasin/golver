import WaitOrder

namespace Golver.GameModel.OutcomeScore

/-! Payoffs in this module use half units for the pass coordinate.
Physical resources, ko threats, and both consumption lists retain their
original units. Comparison uses the existing order on InfinitePass.Value. -/

/-- Embed the original scale before comparing ordinary and permanent endings. -/
def embed : InfinitePass.Value → InfinitePass.Value
  | .dead => .dead
  | .ko r h => .ko { r with passes := 2 * r.passes } h
  | .alive => .alive

private theorem compare_double (a b : Int) : compare (2 * a) (2 * b) = compare a b := by
  cases h : compare a b with
  | lt => apply Int.compare_eq_lt.mpr; have := Int.compare_eq_lt.mp h; omega
  | eq => apply Int.compare_eq_eq.mpr; rw [Int.compare_eq_eq.mp h]
  | gt => apply Int.compare_eq_gt.mpr; have := Int.compare_eq_gt.mp h; omega

/-- Every strict comparison and every tie, including ties of different
consumption histories, is preserved by the new units. -/
theorem embed_compare (a b : InfinitePass.Value) :
    (embed a).compare (embed b) = a.compare b := by
  cases a <;> cases b <;> first
    | rfl
    | simp [embed, InfinitePass.Value.compare, Resources.compare, compare_double]

theorem embed_score_le_iff (a b : InfinitePass.Value) :
    (embed a).score ≤ (embed b).score ↔ a.score ≤ b.score := by
  change ((embed a).compare (embed b)).isLE = true ↔ (a.compare b).isLE = true
  rw [embed_compare]

/-- Twice the mean of the two physical balances during a clean pass cycle. -/
def meanPass (balance : Int) (first : Side) : Int := 2 * balance + first.defenderSign

theorem meanPass_is_sum (balance : Int) (first : Side) :
    meanPass balance first = balance + (balance + first.defenderSign) := by
  unfold meanPass
  omega

theorem meanPass_phase (balance : Int) (first : Side) :
    meanPass (balance + first.defenderSign) first.opponent = meanPass balance first := by
  cases first <;> simp [meanPass, Side.defenderSign, Side.opponent] <;> omega

theorem meanPass_translate (p k : Int) (s : Side) :
    meanPass (p + k) s = meanPass p s + 2 * k := by
  unfold meanPass
  omega

theorem meanPass_reverse (p : Int) (s : Side) :
    meanPass (-p) s.opponent = -meanPass p s := by
  cases s <;> simp [meanPass, Side.defenderSign, Side.opponent] <;> omega

/-- In half units, translation of the physical balance, invariance under
observing one pass later, and exchanging the signs and roles force this scalar. -/
theorem meanPass_unique (F : Int → Side → Int)
    (translate : ∀ p k s, F (p + k) s = F p s + 2 * k)
    (phase : ∀ p s, F (p + s.defenderSign) s.opponent = F p s)
    (reverse : ∀ p s, F (-p) s.opponent = -F p s) : F = meanPass := by
  have ht := translate 0 (-1) .defense
  have hp := phase 0 .attack
  have hr := reverse 0 .attack
  simp [Side.defenderSign, Side.opponent] at hp hr ht
  funext p s
  have hx := translate 0 p s
  cases s <;> simp [meanPass, Side.defenderSign] at hx ⊢ <;> omega

/-- Mean pass coordinate together with both complete consumption histories. -/
def meanValue (balance : Resources) (turn : Side) (history : InfinitePass.TieBreak) :
    InfinitePass.Value :=
  .ko { balance with passes := meanPass balance.passes turn } history

/-- Observing a permanent tail one pass later changes its normalized order
from prefix·ωs to prefix·s·ω(opp s). Both presentations, with the same previous
threat and pass history, represent exactly the same full score. -/
theorem meanValue_reanchor (r : Resources) (s : Side)
    (prior : List InfinitePass.PassConsumption) (threats : List Side) :
    (meanValue r s ⟨prior ++ [.infinite s], threats⟩).score =
    (meanValue { r with passes := r.passes + s.defenderSign } s.opponent
      ⟨prior ++ [.once s, .infinite s.opponent], threats⟩).score := by
  apply (InfinitePass.Value.score_eq_iff _ _).2
  unfold meanValue
  simp only [meanPass_phase, InfinitePass.Value.compare,
    Std.ReflCmp.compare_self (cmp := Resources.compare), InfinitePass.comparePasses_common_prefix]
  rw [InfinitePass.shifted_wait_ties s []]
  exact Std.ReflCmp.compare_self (cmp := GameModel.TieBreak.compare)
    (a := (⟨[], threats⟩ : GameModel.TieBreak))

/-- Candidate score for the canonical marked state just after the first clean
pair. The caller supplies the domain on which this adjudication is used. -/
def meanWait (external : Resources) (marked : InfinitePass.State B n) : InfinitePass.Value :=
  meanValue (external.add marked.finite.resources) marked.finite.core.turn
    (InfinitePass.makeTieBreak marked.intervals marked.finite.history)

end Golver.GameModel.OutcomeScore
