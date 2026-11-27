import OmegaOperator

namespace Golver.OmegaGame

open OmegaFix

private theorem outside_of_sub {A B : Region n} (sub : Sub A B) (v : Fin n) (h : B v = false) :
    A v = false := by
  cases ha : A v with
  | false => rfl
  | true => have yes := sub v ha; simp [h] at yes

/-- On the losing side the first outer fixed-point iteration to remove a
vertex supplies its rank. The attacker keeps the rank nonincreasing, and
strictly decreases it on every visit to the target. -/
theorem losing_cert (g : Arena n) (hit : Region n) :
    ∃ rank : Fin n → Nat, ∀ v, solveBuchi g hit v = false →
      CanForce g false v (fun w => solveBuchi g hit w = false ∧ rank w ≤ rank v ∧
        (hit v = true → rank w < rank v)) := by
  classical
  let layer := iterate (attractor g hit) top
  have loses : ∀ v, solveBuchi g hit v = layer n v := fun v => rfl
  -- A sentinel makes the rank total even on vertices in the winning region.
  have first (v : Fin n) : ∃ i, (layer i v = false ∨ i = n+1) ∧
      ∀ j, layer j v = false ∨ j = n+1 → i ≤ j :=
    least_level ⟨n+1, Or.inr rfl⟩
  let rank (v : Fin n) := (first v).choose
  have least {v : Fin n} {j : Nat} (hj : layer j v = false) : rank v ≤ j :=
    (first v).choose_spec.2 _ (Or.inl hj)
  have below {v : Fin n} {j : Nat} (hj : j ≤ n) (out : layer j v = false) :
      solveBuchi g hit v = false ∧ rank v ≤ j := by
    rw [loses]
    exact ⟨outside_of_sub (down_nest (attractor_mono g hit) hj) v out, least out⟩
  refine ⟨rank, ?_⟩
  intro v loss
  have bound := least ((loses v) ▸ loss)
  have out : layer (rank v) v = false :=
    (first v).choose_spec.1.resolve_right (show rank v ≠ n + 1 by omega)
  cases kdef : rank v with
  | zero =>
    rw [kdef] at out
    contradiction
  | succ k =>
    rw [kdef] at out bound
    change CanForce g false v (fun w => solveBuchi g hit w = false ∧ rank w ≤ k+1 ∧
      (hit v = true → rank w < k+1))
    have layerEq : step g hit (layer k) (layer (k+1)) v = false :=
      (congrFun (lfp_fixed (step_mono g hit (layer k))) v).trans out
    by_cases seen : hit v = true
    · have neg : pre g (layer k) v = false := by
        cases hp : pre g (layer k) v with
        | false => rfl
        | true => simp [step, seen, hp] at layerEq
      apply canForce_mono _ ((pre_false_iff g (layer k) v).mp neg)
      intro w hw
      obtain ⟨lost, small⟩ := below (by omega : k ≤ n) hw
      exact ⟨lost, by omega, fun _ => by omega⟩
    · have neg : pre g (layer (k+1)) v = false := by
        cases hp : pre g (layer (k+1)) v with
        | false => rfl
        | true => simp [step, hp] at layerEq
      apply canForce_mono _ ((pre_false_iff g (layer (k+1)) v).mp neg)
      intro w hw
      obtain ⟨lost, small⟩ := below bound hw
      exact ⟨lost, small, fun h => (seen h).elim⟩

end Golver.OmegaGame
