import WaitCompile

/-! Small finite board games that exercise the permanent-wait proposal through
the same compiler as any other game. -/
namespace Golver.GameModel.WaitExamples

open WaitCompile

/-- If both sides can force a Ko by taking their own exit, the value of the
wait is a Ko for every permanent adjudication. Its precise score can vary. -/
theorem bilateral_ko (turn : Side) (a d : Resources) (atb dtb : InfinitePass.TieBreak)
    (f : Outcome) : ∃ r t,
    WaitMinimax.value turn (.ko a atb) (.ko d dtb) f = .ko r t := by
  have bounds := WaitMinimax.between_exits turn (.ko a atb) (.ko d dtb) f
  cases h : WaitMinimax.value turn (.ko a atb) (.ko d dtb) f with
  | ko r t => exact ⟨r, t, rfl⟩
  | dead =>
    rw [h] at bounds
    have impossible := bounds.1
    unfold WaitMinimax.lower at impossible
    split at impossible <;> contradiction
  | alive =>
    rw [h] at bounds
    have impossible := bounds.2
    unfold WaitMinimax.upper at impossible
    split at impossible <;> contradiction

/-- Only the attacker can change the outer board. On the inner board both
players can only pass. Neither board itself is a terminal. -/
private def game : Game Bool 1 where
  boards := [false, true]
  covers := by intro b; cases b <;> simp
  terminal := fun _ => none
  place b t _ := if b = false ∧ t = .attack then some true else none

private theorem changes (b : Bool) : WaitBoard.PlacingChanges game b := by
  intro t p
  cases b <;> cases t <;> simp [game]

private def outer : Core Bool 1 := Core.initial false .attack 1

/-- On a board with no exit even a Ko adjudication is returned intact. -/
theorem no_exit_ko :
    let ko := InfinitePass.Value.ko ⟨1, -1⟩ ⟨[.infinite .attack], [.defense]⟩
    (compile game changes .zero (fun _ => ko) (Core.initial true .attack 1)).value = ko := by
  decide +kernel

/-- Requiring two *different* marked intervals makes the attacker's timing
observable. The attacker can wait in the outer interval, leave it and wait
forever in the inner one, even though the outer fallback is Alive. -/
theorem nested_wait_depends_on_adjudication :
    (compile game changes .zero (fun _ => .alive) outer).value = .alive ∧
    (compile game changes .zero
      (fun s => if s.intervals.length ≥ 2 then .dead else .alive) outer).value = .dead := by
  decide +kernel

end Golver.GameModel.WaitExamples
