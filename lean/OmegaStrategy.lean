import Std

namespace Golver.OmegaStrategy

private theorem attains_minimum (rank : Nat → Nat) :
    ∃ i, ∀ j, rank i ≤ rank j := by
  suffices h : ∀ r, (∃ i, rank i = r) → ∃ i, ∀ j, rank i ≤ rank j from
    h (rank 0) ⟨0, rfl⟩
  intro r
  induction r using Nat.strongRecOn with
  | ind r ih =>
    rintro ⟨i, hi⟩
    by_cases lower : ∃ j, rank j < r
    · obtain ⟨j, hj⟩ := lower
      exact ih (rank j) hj ⟨j, rfl⟩
    · refine ⟨i, fun j => ?_⟩
      have hnot : ¬ rank j < r := fun hj => lower ⟨j, hj⟩
      omega

/-- A nonnegative rank cannot decrease forever after the last visit to a target. -/
theorem infinitely_often_of_descends (hit : Nat → Prop) (rank : Nat → Nat)
    (step : ∀ i, ¬ hit i → rank (i+1) < rank i) : ∀ i, ∃ j, i ≤ j ∧ hit j := by
  intro i
  obtain ⟨k, minimal⟩ := attains_minimum (fun k => rank (i+k))
  refine ⟨i+k, by omega, ?_⟩
  apply Classical.byContradiction
  intro no
  have strict := step (i+k) no
  have weak := minimal (k+1)
  change rank (i+k) ≤ rank (i+k+1) at weak
  omega

/-- A nonincreasing nonnegative rank can decrease at only finitely many target visits. -/
theorem eventually_never_of_descends (hit : Nat → Prop) (rank : Nat → Nat)
    (weak : ∀ i, rank (i+1) ≤ rank i) (strict : ∀ i, hit i → rank (i+1) < rank i) :
    ∃ i, ∀ j, i ≤ j → ¬ hit j := by
  obtain ⟨i, minimal⟩ := attains_minimum rank
  refine ⟨i, fun j later => ?_⟩
  have upper : rank j ≤ rank i := by
    induction later with
    | refl => exact Nat.le_refl _
    | step k ih => exact Nat.le_trans (weak _) ih
  intro yes
  have lo := minimal (j+1)
  have lt := strict j yes
  omega

end Golver.OmegaStrategy
