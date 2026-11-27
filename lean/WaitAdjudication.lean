import WaitOrder

/-! The payoff when neither side leaves a stable waiting interval. -/
namespace Golver.GameModel.WaitAdjudication

variable {B : Type} {n : Nat} [DecidableEq B]

/-- Use the attacker's best legal board opening. A Ko settles as Dead only
if a separate reading from this board at zero resources beats neutral Ko. -/
def attackDuty (g : Game B n) (board : B) : Option InfinitePass.Value → InfinitePass.Value
  | none => .alive
  | some (.ko resources order) =>
    if g.afterPassRevisit Resources.zero board = some .dead then .dead
    else .ko resources order
  | some value => value

theorem ko_settles_dead_iff (g : Game B n) (board : B) (r : Resources) (order : InfinitePass.TieBreak) :
    attackDuty g board (some (.ko r order)) = .dead ↔
      g.CanForceAfterPasses Resources.zero board := by
  rw [← (g.afterPassRevisit_spec Resources.zero board).1]
  simp [attackDuty]

theorem ko_preserved_without_shortcut (g : Game B n) (board : B) (r : Resources)
    (order : InfinitePass.TieBreak)
    (h : ¬ g.CanForceAfterPasses Resources.zero board) :
    attackDuty g board (some (.ko r order)) = .ko r order := by
  rw [attackDuty, (g.afterPassRevisit_spec Resources.zero board).2.mpr h]
  rfl

theorem alive_iff (g : Game B n) (board : B) (opening : Option InfinitePass.Value) :
    attackDuty g board opening = .alive ↔ opening = none ∨ opening = some .alive := by
  cases opening with
  | none => simp [attackDuty]
  | some value => cases value <;> simp [attackDuty] <;> split <;> simp_all

theorem le_opening (g : Game B n) (board : B) (opening : InfinitePass.Value) :
    attackDuty g board (some opening) ≤ opening := by
  cases opening with
  | dead => rfl
  | alive => rfl
  | ko r order =>
    simp only [attackDuty]
    split
    · rfl
    · exact Std.le_refl _

end Golver.GameModel.WaitAdjudication
