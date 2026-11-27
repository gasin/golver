import OmegaStrategy
import OmegaWinning
import OmegaLosing

namespace Golver.OmegaGame

/-- The computed positive side has one positional strategy guaranteeing
visits arbitrarily late against every legal, history-dependent opponent. -/
theorem defender_guarantee (g : Arena n) (hit : Fin n → Bool) (v : Fin n)
    (win : solveBuchi g hit v = true) :
    ∃ p : Policy g, ∀ path, path 0 = v → Follows g true p path →
      ∀ i, ∃ j, i ≤ j ∧ hit (path j) = true := by
  obtain ⟨rank, cert⟩ := winning_cert g hit
  obtain ⟨p, hp⟩ := pick_policy (g := g) true (fun w => solveBuchi g hit w = true)
    (fun w u => solveBuchi g hit u = true ∧ (hit w = false → rank u < rank w)) cert
  refine ⟨p, ?_⟩
  intro path start follows
  have holds (i) : solveBuchi g hit (path i) = true := by
    induction i with
    | zero => simpa [start] using win
    | succ i ih => exact (hp path follows i ih).1
  apply OmegaStrategy.infinitely_often_of_descends _ (fun k => rank (path k))
  intro i miss
  exact (hp path follows i (holds i)).2 (by simpa using miss)

/-- On the complementary side one positional attacker strategy ensures a last
target visit, regardless of how the defender varies moves on repeated vertices. -/
theorem attacker_guarantee (g : Arena n) (hit : Fin n → Bool) (v : Fin n)
    (lose : solveBuchi g hit v = false) :
    ∃ p : Policy g, ∀ path, path 0 = v → Follows g false p path →
      ∃ i, ∀ j, i ≤ j → ¬ hit (path j) = true := by
  obtain ⟨rank, cert⟩ := losing_cert g hit
  obtain ⟨p, hp⟩ := pick_policy (g := g) false (fun w => solveBuchi g hit w = false)
    (fun w u => solveBuchi g hit u = false ∧ rank u ≤ rank w ∧
      (hit w = true → rank u < rank w)) cert
  refine ⟨p, ?_⟩
  intro path start follows
  have holds (i) : solveBuchi g hit (path i) = false := by
    induction i with
    | zero => simpa [start] using lose
    | succ i ih => exact (hp path follows i ih).1
  exact OmegaStrategy.eventually_never_of_descends _ (fun k => rank (path k))
    (fun i => (hp path follows i (holds i)).2.1)
    (fun i => (hp path follows i (holds i)).2.2)

/-- Correctness of the finite nested iteration against full infinite paths.
A legal match of opposing strategies witnesses the reverse implication. -/
theorem buchi_correct (g : Arena n) (hit : Fin n → Bool) (v : Fin n) :
    solveBuchi g hit v = true ↔
    ∃ p : Policy g, ∀ path, path 0 = v → Follows g true p path →
      ∀ i, ∃ j, i ≤ j ∧ hit (path j) = true := by
  refine ⟨defender_guarantee g hit v, ?_⟩
  rintro ⟨d, hd⟩
  cases h : solveBuchi g hit v with
  | true => rfl
  | false =>
    obtain ⟨a, ha⟩ := attacker_guarantee g hit v h
    let path := matchPath g d a v
    obtain ⟨fd, fa⟩ := match_both g d a v
    obtain ⟨i, endOf⟩ := ha path rfl fa
    obtain ⟨j, later, visit⟩ := hd path rfl fd i
    exact (endOf j later visit).elim

end Golver.OmegaGame
