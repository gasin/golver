import GoRank
import WaitCompile

/-! A unique fresh valuation for each of two fixed rules. Its specification
uses guaranteed thresholds and is independent of the choice of solver. -/
namespace Golver.GameModel.InitialValuation

open Golver OmegaGame GoArena GoRank
variable {B : Type} {n k z : Nat} [DecidableEq B]

/-- Every opponent reply to this policy scores at least the threshold.
Both the physical history and the supplied monitor start fresh at each core. -/
def Guarantees (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (fresh : Fin k) (c : Core B n) (q : Fin (z+2)) : Prop :=
  ∃ d : Policy (compile g update), ∀ moves (h : ContinuingPlay.Legal g (State.initial c) moves),
    Obeys g update (State.initial c) fresh true d moves →
      q ≤ score g update classify (State.initial c) fresh moves h

/-- The threshold characterization is independent of the solver. -/
def Satisfies (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (fresh : Fin k) (V : Core B n → Fin (z+2)) : Prop :=
  ∀ c q, q ≤ V c ↔ Guarantees g update classify fresh c q

theorem solve_satisfies (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (fresh : Fin k) :
    Satisfies g update classify fresh (fun c => solve g update classify (State.initial c) fresh) := by
  intro c q
  obtain ⟨⟨d,hd⟩,⟨a,ha⟩⟩ := physical_saddle g update classify (State.initial c) fresh
  constructor
  · intro lower
    exact ⟨d, fun moves h follows => Fin.le_trans lower (hd moves h follows)⟩
  · rintro ⟨d',hd'⟩
    obtain ⟨moves,h,od,oa,_⟩ := realize_match g update (State.initial c) fresh d' a
    exact Fin.le_trans (hd' moves h od) (ha moves h oa)

/-- One simultaneous valuation of *all* cores meets the play-based
specification. It is the only such function. -/
theorem exists_unique_valuation (g : Game B n) (update : Monitor B n k)
    (classify : Grades B n k z) (fresh : Fin k) :
    ∃ V, Satisfies g update classify fresh V ∧
      ∀ W, Satisfies g update classify fresh W → W = V := by
  let V c := solve g update classify (State.initial c) fresh
  have hv : Satisfies g update classify fresh V := solve_satisfies g update classify fresh
  refine ⟨V, hv, ?_⟩
  intro W hw
  funext c
  exact Fin.le_antisymm ((hv c _).mpr ((hw c _).mp (Fin.le_refl _)))
    ((hw c _).mpr ((hv c _).mp (Fin.le_refl _)))

end Golver.GameModel.InitialValuation

namespace Golver.GameModel.InitialValuation.FirstMixedReturn

open InfinitePass (Score)

/-- This tree closes a mixed return and lets players choose when to leave a
pure wait. Its terminal labels include ordinary and half-pass Ko scores. -/
def Guarantees (tree : WaitCompile.Continuation) (q : Score) : Prop :=
  ∃ d : WaitStrategies.Policy tree .defense, ∀ a e, WaitStrategies.Plays tree a d e → q ≤ e.pay.score

private theorem cut (tree : WaitCompile.Continuation) (q : Score) :
    q ≤ tree.value.score ↔ Guarantees tree q := by
  obtain ⟨⟨a, upper⟩, ⟨d, lower⟩⟩ := WaitStrategies.policy_saddle tree
  constructor
  · intro le
    exact ⟨d, fun a' e play => Std.le_trans le ((InfinitePass.Value.score_le_iff ..).mpr (lower a' e play))⟩
  · rintro ⟨d', guarantee⟩
    obtain ⟨e, play, _⟩ := WaitStrategies.result_exists_unique tree a d'
    exact Std.le_trans (guarantee a e play) ((InfinitePass.Value.score_le_iff ..).mpr (upper d' e play))

/-- On the existing mixed-return reference, the exact (unbounded) Ko score
is unique simultaneously for all fresh starts once the wait rule is fixed. -/
theorem exists_unique_valuation {B : Type} {n : Nat} [DecidableEq B]
    (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b) (external : Resources)
    (fallback : WaitCompile.Position B n → WaitCompile.Outcome) :
    let tree := WaitCompile.compileWithBilateralMean g changes external fallback
    let satisfies := fun (V : Core B n → Score) => ∀ c q, q ≤ V c ↔ Guarantees (tree c) q
    ∃ V, satisfies V ∧ ∀ W, satisfies W → W = V := by
  intro tree satisfies
  refine ⟨fun c => (tree c).value.score, fun c q => cut (tree c) q, ?_⟩
  intro W hw
  funext c
  apply Std.le_antisymm
  · exact (cut _ _).mpr ((hw c _).mp (Std.le_refl _))
  · exact (hw c _).mpr ((cut _ _).mp (Std.le_refl _))

end Golver.GameModel.InitialValuation.FirstMixedReturn
