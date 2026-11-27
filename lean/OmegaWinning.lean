import OmegaOperator

namespace Golver.OmegaGame
open Golver.OmegaFix

/-- At winning vertices the inner attractor layer supplies a natural rank.
On target vertices the defender can stay in the winning region. At all other
vertices the defender can additionally force a strictly smaller layer. -/
theorem winning_cert (g : Arena n) (hit : Region n) :
    ∃ rank : Fin n → Nat, ∀ v, solveBuchi g hit v = true →
      CanForce g true v (fun w =>
        solveBuchi g hit w = true ∧ (hit v = false → rank w < rank v)) := by
  let W := solveBuchi g hit
  let F := step g hit W
  let seen (v : Fin n) (k : Nat) := iterate F bot k v
  let rank (v : Fin n) := firstHit (seen v) n
  have fixed : lfp F = W := gfp_fixed (attractor_mono g hit)
  have same (v : Fin n) : seen v n = W v := congrFun fixed v
  refine ⟨rank, ?_⟩
  intro v winning
  have final : seen v n = true := (same v).trans winning
  have reached : seen v (rank v) = true := firstHit_mem final
  have nonzero : rank v ≠ 0 := by
    intro h
    rw [h] at reached
    contradiction
  obtain ⟨k, hk⟩ := Nat.exists_eq_succ_of_ne_zero nonzero
  have bound : k ≤ n := by have h := firstHit_le (seen v) n; change rank v ≤ n at h; omega
  rw [hk] at reached
  change ((hit v && pre g W v) || pre g (iterate F bot k) v) = true at reached
  rcases Bool.or_eq_true_iff.mp reached with target | earlier
  · obtain ⟨visited, inside⟩ := Bool.and_eq_true_iff.mp target
    apply canForce_mono _ ((pre_true_iff ..).1 inside)
    intro w belongs
    exact ⟨belongs, fun neg => by simp [visited] at neg⟩
  · apply canForce_mono _ ((pre_true_iff ..).1 earlier)
    intro w was
    have inc := up_nest (step_mono g hit W) bound w was
    have already : rank w ≤ k := firstHit_le_of_mem (p := seen w) bound was
    exact ⟨(same w).symm.trans inc, fun _ => by rw [hk]; omega⟩

end Golver.OmegaGame
