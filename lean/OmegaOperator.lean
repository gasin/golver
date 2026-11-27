import OmegaArena
import OmegaFix

namespace Golver.OmegaGame

open Golver.OmegaFix

/-- Whether the defender can force the next vertex into z in a single turn. -/
def pre (g : Arena n) (z : Region n) : Region n := fun v =>
  if g.defender v then (g.next v).any z else (g.next v).all z

theorem pre_true_iff (g : Arena n) (z : Region n) (v : Fin n) :
    pre g z v = true ↔ CanForce g true v (fun w => z w = true) := by
  cases mine : g.defender v <;> simp [CanForce, pre, mine]

theorem pre_false_iff (g : Arena n) (z : Region n) (v : Fin n) :
    pre g z v = false ↔ CanForce g false v (fun w => z w = false) := by
  cases mine : g.defender v <;> simp [CanForce, pre, mine, List.all_eq_false, List.any_eq_false]

theorem pre_mono (g : Arena n) : Mono (pre g) := by
  intro a b hab v hv
  exact (pre_true_iff ..).2 <| canForce_mono hab ((pre_true_iff ..).1 hv)

/-- In the inner attractor it suffices either to enter a previous inner
layer, or to see the target and force a return to the outer region. -/
def step (g : Arena n) (hit outer inner : Region n) : Region n := fun v =>
  (hit v && pre g outer v) || pre g inner v

private theorem step_incl (g : Arena n) {h h' z z' y y' : Region n}
    (hh : Sub h h') (hz : Sub z z') (hy : Sub y y') :
    Sub (step g h z y) (step g h' z' y') := by
  intro v good
  simp only [step, Bool.or_eq_true, Bool.and_eq_true] at good ⊢
  rcases good with ⟨hit, next⟩ | inner
  · exact Or.inl ⟨hh _ hit, pre_mono g hz _ next⟩
  · exact Or.inr (pre_mono g hy _ inner)

theorem step_mono (g : Arena n) (hit outer : Region n) : Mono (step g hit outer) :=
  fun _ _ hy => step_incl g (sub_refl hit) (sub_refl outer) hy

def attractor (g : Arena n) (hit outer : Region n) : Region n := lfp (step g hit outer)

theorem attractor_incl (g : Arena n) {hit hit' z z' : Region n}
    (hh : Sub hit hit') (hz : Sub z z') : Sub (attractor g hit z) (attractor g hit' z') := by
  apply lfp_fun_mono (step_mono ..) (step_mono ..)
  exact fun s => step_incl g hh hz (sub_refl s)

theorem attractor_mono (g : Arena n) (hit : Region n) : Mono (attractor g hit) :=
  fun _ _ hz => attractor_incl g (sub_refl _) hz

/-- The two fixed points each require at most n iterations. -/
def solveBuchi (g : Arena n) (hit : Region n) : Region n := gfp (attractor g hit)

theorem solveBuchi_mono (g : Arena n) : Mono (solveBuchi g) := by
  intro h h' hh
  apply gfp_fun_mono (attractor_mono ..) (attractor_mono ..)
  exact fun s => attractor_incl g hh (sub_refl s)

end Golver.OmegaGame
