import Std

/-! Ordered grades for arbitrary infinite plays, including those that never
repeat periodically. A threshold is exceeded at arbitrarily late turns.
The finite-game solver decides whether a player can guarantee this property;
reading off the grade of an arbitrary input stream is not computable in general. -/
namespace Golver.OmegaOutcome

private def scan (qualifies : Fin (m+1) → Bool) : List (Fin (m+1)) → Fin (m+1)
  | [] => 0
  | x :: xs =>
    let best := scan qualifies xs
    if qualifies x && decide (best ≤ x) then x else best

private theorem scan_true (qualifies : Fin (m+1) → Bool) (base : qualifies 0 = true)
    (xs : List (Fin (m+1))) : qualifies (scan qualifies xs) = true := by
  induction xs with
  | nil => exact base
  | cons x xs ih =>
    simp only [scan, Bool.and_eq_true, decide_eq_true_eq]
    split
    next h => exact h.1
    next _ => exact ih

private theorem le_scan (qualifies : Fin (m+1) → Bool) (q : Fin (m+1))
    (yes : qualifies q = true) (xs : List (Fin (m+1))) (mem : q ∈ xs) :
    q ≤ scan qualifies xs := by
  induction xs with
  | nil => simp at mem
  | cons x xs ih =>
    rcases List.mem_cons.mp mem with rfl | later
    · simp only [scan, yes, Bool.true_and, decide_eq_true_eq]
      split <;> omega
    · specialize ih later
      simp only [scan, Bool.and_eq_true, decide_eq_true_eq]
      split <;> grind

/-- Largest passing threshold, or zero if no tested grade passes. -/
def greatest (qualifies : Fin (m+1) → Bool) : Fin (m+1) :=
  scan qualifies (List.finRange (m+1))

theorem greatest_qualifies (qualifies : Fin (m+1) → Bool) (base : qualifies 0 = true) :
    qualifies (greatest qualifies) = true := scan_true _ base _

theorem le_greatest (qualifies : Fin (m+1) → Bool) {q : Fin (m+1)} (yes : qualifies q = true) :
    q ≤ greatest qualifies := le_scan _ _ yes _ (by simp)

def Threshold (u : Nat → Fin (m+1)) (q : Fin (m+1)) : Prop :=
  ∀ k, ∃ j, k ≤ j ∧ q ≤ u j

noncomputable def grade (u : Nat → Fin (m+1)) : Fin (m+1) := by
  classical
  exact greatest (fun q => decide (Threshold u q))

theorem threshold_iff (u : Nat → Fin (m+1)) (q : Fin (m+1)) :
    Threshold u q ↔ q ≤ grade u := by
  classical
  have zero : Threshold u 0 := fun k => ⟨k, Nat.le_refl _, Nat.zero_le _⟩
  constructor
  · intro h
    exact le_greatest _ (decide_eq_true h)
  · intro le
    have h := greatest_qualifies (fun x => decide (Threshold u x)) (decide_eq_true zero)
    have often : Threshold u (grade u) := of_decide_eq_true h
    intro k
    obtain ⟨j, hj, hq⟩ := often k
    exact ⟨j, hj, by omega⟩

/-- The selected rank itself really occurs infinitely often. -/
theorem grade_recurs (u : Nat → Fin (m+1)) : ∀ k, ∃ j, k ≤ j ∧ u j = grade u := by
  let r := grade u
  have often := (threshold_iff u r).2 (Nat.le_refl _)
  intro k
  by_cases top : r.val = m
  · obtain ⟨j,hj,h⟩ := often k
    exact ⟨j,hj,Fin.ext (by change _ = r.val; omega)⟩
  · let next : Fin (m+1) := ⟨r.val+1, by omega⟩
    have no : ¬ Threshold u next := by
      intro h
      have := (threshold_iff u next).1 h
      change r.val+1 ≤ r.val at this
      omega
    obtain ⟨i, cutoff⟩ := Classical.not_forall.mp no
    obtain ⟨j, hj, ge⟩ := often (max k i)
    have upper : ¬ next ≤ u j := fun le => cutoff ⟨j, by omega, le⟩
    change ¬ r.val+1 ≤ (u j).val at upper
    exact ⟨j, by omega, Fin.ext (by change _ = r.val; omega)⟩

/-- Finite prefixes and the arbitrary time used to enter an absorbing
terminal do not affect the grade. -/
theorem grade_tail (u : Nat → Fin (m+1)) (cut : Nat) :
    grade (fun k => u (cut+k)) = grade u := by
  have same (q : Fin (m+1)) : Threshold (fun k => u (cut+k)) q ↔ Threshold u q := by
    constructor
    · intro frequent k
      obtain ⟨j, hj, yes⟩ := frequent k
      exact ⟨cut+j, by omega, yes⟩
    · intro frequent k
      obtain ⟨j, hj, yes⟩ := frequent (cut+k)
      exact ⟨j-cut, by omega, by simpa only [Nat.add_sub_of_le (show cut ≤ j by omega)] using yes⟩
  apply Fin.le_antisymm
  · apply (threshold_iff u _).1
    exact (same _).1 ((threshold_iff _ _).2 (Nat.le_refl _))
  · apply (threshold_iff _ _).1
    exact (same _).2 ((threshold_iff _ _).2 (Nat.le_refl _))

theorem grade_eventually_constant (u : Nat → Fin (m+1)) (q : Fin (m+1)) (cut : Nat)
    (stable : ∀ j, cut ≤ j → u j = q) : grade u = q := by
  obtain ⟨j, hj, eq⟩ := grade_recurs u cut
  exact eq.symm.trans (stable j hj)

end Golver.OmegaOutcome
