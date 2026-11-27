import Std

namespace Golver.OmegaGame

/-- An absorbing self-loop represents a completed game. Every other vertex
keeps its legal moves even after repeated visits. -/
structure Arena (n : Nat) where
  defender : Fin n → Bool
  next : Fin n → List (Fin n)
  live : ∀ v, next v ≠ []

def CanForce (g : Arena n) (side : Bool) (v : Fin n) (P : Fin n → Prop) : Prop :=
  if g.defender v = side then ∃ w ∈ g.next v, P w else ∀ w ∈ g.next v, P w

theorem canForce_mono {g : Arena n} {side : Bool} {v : Fin n} {P Q : Fin n → Prop}
    (h : ∀ w, P w → Q w) (p : CanForce g side v P) : CanForce g side v Q := by
  unfold CanForce at *
  by_cases mine : g.defender v = side <;> simp only [mine, ↓reduceIte] at p ⊢
  · obtain ⟨w, hw, hp⟩ := p
    exact ⟨w, hw, h w hp⟩
  · exact fun w hw => h w (p w hw)

/-- Strategies choose one actual successor, including on vertices away from
the eventual play. The other player's choices remain unrestricted. -/
structure Policy (g : Arena n) where
  move : Fin n → Fin n
  legal : ∀ v, move v ∈ g.next v

def Follows (g : Arena n) (side : Bool) (p : Policy g) (path : Nat → Fin n) : Prop :=
  ∀ i, path (i+1) ∈ g.next (path i) ∧ (g.defender (path i) = side → path (i+1) = p.move (path i))

theorem pick_policy {g : Arena n} (side : Bool) (P : Fin n → Prop) (post : Fin n → Fin n → Prop)
    (h : ∀ v, P v → CanForce g side v (post v)) :
    ∃ p : Policy g, ∀ path, Follows g side p path → ∀ i, P (path i) → post (path i) (path (i+1)) := by
  classical
  have select (v : Fin n) : ∃ w ∈ g.next v, P v → g.defender v = side → post v w := by
    by_cases good : P v ∧ g.defender v = side
    · obtain ⟨w, hw, best⟩ : ∃ w ∈ g.next v, post v w := by simpa [CanForce, good.2] using h v good.1
      exact ⟨w, hw, fun _ _ => best⟩
    · have ex := List.exists_mem_of_ne_nil (g.next v) (g.live v)
      obtain ⟨w,hw⟩ := ex
      exact ⟨w,hw,fun a b => (good ⟨a,b⟩).elim⟩
  let p : Policy g := ⟨fun v => (select v).choose, fun v => (select v).choose_spec.1⟩
  refine ⟨p, ?_⟩
  intro path ok i hp
  by_cases mine : g.defender (path i) = side
  · rw [(ok i).2 mine]
    exact (select _).choose_spec.2 hp mine
  · exact (by simpa [CanForce, mine] using h (path i) hp : ∀ w ∈ g.next (path i), post (path i) w) _ (ok i).1

def matchPath (g : Arena n) (d a : Policy g) (v : Fin n) : Nat → Fin n
  | 0 => v
  | k+1 => let w := matchPath g d a v k; if g.defender w then d.move w else a.move w

theorem match_both (g : Arena n) (d a : Policy g) (v : Fin n) :
    Follows g true d (matchPath g d a v) ∧ Follows g false a (matchPath g d a v) := by
  constructor <;> intro k <;> rw [matchPath] <;>
    cases h : g.defender (matchPath g d a v k) <;> simp [d.legal, a.legal]

end Golver.OmegaGame
