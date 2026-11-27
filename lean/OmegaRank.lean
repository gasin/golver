import OmegaGame
import OmegaOutcome

/-! A terminating reference solver for one explicit rule on unrestricted
finite games. Terminal vertices are absorbing. The designer assigns a grade
to each vertex (possibly carrying finite memory). The payoff of a play is
the highest grade that occurs infinitely often. -/
namespace Golver.OmegaRank

open OmegaGame OmegaOutcome

def target (labels : Fin n → Fin (m+1)) (q : Fin (m+1)) (v : Fin n) : Bool :=
  decide (q ≤ labels v)

/-- Finite computation over all thresholds; it never follows an unbounded
play to discover whether a target will recur. -/
def solve (g : Arena n) (labels : Fin n → Fin (m+1)) (v : Fin n) : Fin (m+1) :=
  greatest fun q => solveBuchi g (target labels q) v

private theorem zero_wins (g : Arena n) (labels : Fin n → Fin (m+1)) (v : Fin n) :
    solveBuchi g (target labels 0) v = true := by
  cases h : solveBuchi g (target labels 0) v with
  | true => rfl
  | false =>
    obtain ⟨a, ha⟩ := attacker_guarantee g (target labels 0) v h
    obtain ⟨i, no⟩ := ha (matchPath g a a v) rfl (match_both g a a v).2
    exact (no i (Nat.le_refl _) (decide_eq_true (Nat.zero_le _))).elim

/-- The computed grade is attained by opposed guarantees against every
play of the other side, including history-dependent, nonperiodic replies. -/
theorem saddle (g : Arena n) (labels : Fin n → Fin (m+1)) (v : Fin n) :
    let r := solve g labels v
    (∃ d : Policy g, ∀ x, x 0 = v → Follows g true d x →
      r ≤ grade (fun i => labels (x i))) ∧
    (∃ a : Policy g, ∀ x, x 0 = v → Follows g false a x →
      grade (fun i => labels (x i)) ≤ r) := by
  let r := solve g labels v
  obtain ⟨d, hd⟩ := defender_guarantee g (target labels r) v
    (greatest_qualifies (fun q => solveBuchi g (target labels q) v) (zero_wins g labels v))
  constructor
  · refine ⟨d, fun x root ok => (threshold_iff _ _).1 ?_⟩
    intro k
    obtain ⟨j,hj,yes⟩ := hd x root ok k
    exact ⟨j,hj,of_decide_eq_true yes⟩
  · by_cases top : r.val = m
    · exact ⟨d, fun x _ _ => by change _ ≤ r.val; omega⟩
    · let next : Fin (m+1) := ⟨r.val+1, by omega⟩
      have lose : solveBuchi g (target labels next) v = false := by
        cases h : solveBuchi g (target labels next) v with
        | false => rfl
        | true =>
          have bad := le_greatest (fun q => solveBuchi g (target labels q) v) h
          change r.val+1 ≤ r.val at bad
          omega
      obtain ⟨a, ha⟩ := attacker_guarantee g (target labels next) v lose
      refine ⟨a, fun x root ok => ?_⟩
      obtain ⟨i,never⟩ := ha x root ok
      have no : ¬ Threshold (fun j => labels (x j)) next := by
        intro often
        obtain ⟨j,hj,ge⟩ := often i
        exact never j hj (decide_eq_true ge)
      rw [threshold_iff] at no
      change ¬ r.val+1 ≤ _ at no
      change _ ≤ r.val
      omega

/-- Both guaranteeing policies can play one another; their common path has
exactly the computed grade. -/
theorem optimal_play_exists (g : Arena n) (labels : Fin n → Fin (m+1)) (v : Fin n) :
    ∃ d a : Policy g, grade (fun i => labels (matchPath g d a v i)) = solve g labels v := by
  obtain ⟨⟨d,hd⟩,⟨a,ha⟩⟩ := saddle g labels v
  exact ⟨d,a,Fin.le_antisymm (ha _ rfl (match_both ..).2) (hd _ rfl (match_both ..).1)⟩

end Golver.OmegaRank
