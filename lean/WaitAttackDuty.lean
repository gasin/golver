import WaitCompile

/-! Guarantees for the permanent-wait rule with an obligatory attack opening. -/
namespace Golver.GameModel.WaitAttackDuty

open WaitCompile WaitComposition WaitStrategies

variable {B : Type} {n : Nat} [DecidableEq B]

/-- A shortcut from a Ko to Dead requires an attack strategy in the separate,
fresh reading. The reading has no inherited pass order or resource balance. -/
theorem ko_settles_dead_iff (g : Game B n) (s : Position B n)
    (r : Resources) (order : InfinitePass.TieBreak) :
    attackDuty g s (some (.ko r order)) = .dead ↔
      g.CanForceAfterPasses Resources.zero s.finite.core.board :=
  WaitAdjudication.ko_settles_dead_iff g s.finite.core.board r order

/-- If the shortcut is unavailable, use the full Ko score of the attack exit. -/
theorem ko_preserved_without_shortcut (g : Game B n) (s : Position B n)
    (r : Resources) (order : InfinitePass.TieBreak)
    (h : ¬ g.CanForceAfterPasses Resources.zero s.finite.core.board) :
    attackDuty g s (some (.ko r order)) = .ko r order :=
  WaitAdjudication.ko_preserved_without_shortcut g s.finite.core.board r order h

theorem adjudication_alive_iff (g : Game B n) (s : Position B n) (attack : Option Outcome) :
    attackDuty g s attack = .alive ↔ attack = none ∨ attack = some .alive :=
  WaitAdjudication.alive_iff g s.finite.core.board attack

/-- Passing forever guarantees the permanent payoff at a bilateral wait.
An earlier attack exit can change the result only in the defender's favor. -/
theorem defender_can_wait (g : Game B n) (s : Position B n)
    (turn : Side) (a d : Outcome) (attacker : WaitMinimax.Stop) :
    let f := attackDuty g s (some a)
    f ≤ WaitMinimax.payoff a d f (WaitMinimax.firstExit turn attacker none) := by
  cases attacker with
  | none => exact Std.le_refl _
  | some _ => exact WaitAdjudication.le_opening g s.finite.core.board a

/-- With two Ko exits, if the defender prefers waiting for the attack, the
value is the attack exit's full score whenever the Dead shortcut is absent. -/
theorem both_ko_value_of_wait (g : Game B n) (s : Position B n)
    (turn : Side) (ar dr : Resources) (attackOrder defenseOrder : InfinitePass.TieBreak)
    (ordered : (InfinitePass.Value.ko dr defenseOrder : Outcome) ≤ .ko ar attackOrder)
    (noShortcut : ¬ g.CanForceAfterPasses Resources.zero s.finite.core.board) :
    WaitMinimax.value turn (.ko ar attackOrder) (.ko dr defenseOrder)
        (attackDuty g s (some (.ko ar attackOrder))) = .ko ar attackOrder := by
  rw [ko_preserved_without_shortcut g s ar attackOrder noShortcut]
  cases turn <;> simp [WaitMinimax.value, WaitMinimax.lower, WaitMinimax.upper, ordered, Std.le_refl]

/-- Both bounds are against arbitrary per-turn policies, including policies
that change their later replies after a finite delay. -/
def Guarantees (tree : Continuation) (q : InfinitePass.Score) : Prop :=
  (∃ a : Policy tree .attack, ∀ d e, Plays tree a d e → e.pay.score ≤ q) ∧
  (∃ d : Policy tree .defense, ∀ a e, Plays tree a d e → q ≤ e.pay.score)

theorem guarantees_value (tree : Continuation) : Guarantees tree tree.value.score :=
  policy_saddle tree

theorem guarantees_eq (tree : Continuation) (q : InfinitePass.Score)
    (h : Guarantees tree q) : q = tree.value.score := by
  obtain ⟨⟨a, ha⟩, ⟨d, hd⟩⟩ := h
  obtain ⟨⟨bestA, hA⟩, ⟨bestD, hD⟩⟩ := guarantees_value tree
  obtain ⟨lo, hlo, _⟩ := result_exists_unique tree bestA d
  obtain ⟨hi, hhi, _⟩ := result_exists_unique tree a bestD
  exact Std.le_antisymm (Std.le_trans (hd _ _ hlo) (hA _ _ hlo))
    (Std.le_trans (hD _ _ hhi) (ha _ _ hhi))

/-- The terminating board compiler computes the unique score guaranteed by
both sides. Distinct encodings of the same ordered Ko score are identified. -/
theorem unique_value (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (e : Resources) (root : Core B n) :
    let tree := compileWithAttackDuty g changes e root
    Guarantees tree tree.value.score ∧ ∀ q, Guarantees tree q → q = tree.value.score :=
  ⟨guarantees_value _, guarantees_eq _⟩

/-- A fixed pair of per-turn policies determines one ending, including when
both sides pass forever in a reachable waiting interval. -/
theorem unique_ending (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (e : Resources) (root : Core B n) :
    let tree := compileWithAttackDuty g changes e root
    ∀ (a : Policy tree .attack) (d : Policy tree .defense),
      ∃ result, Plays tree a d result ∧ ∀ other, Plays tree a d other → other = result := by
  intro tree a d
  exact result_exists_unique tree a d

/-- Outcome guarantees for the solver, with all other choices left to the opponent. -/
def CanForce (tree : Continuation) (side : Side) (target : Outcome) : Prop :=
  match side with
  | .attack => ∃ a : Policy tree .attack, ∀ d e, Plays tree a d e → e.pay = target
  | .defense => ∃ d : Policy tree .defense, ∀ a e, Plays tree a d e → e.pay = target

private theorem below_dead_iff (v : Outcome) : v ≤ .dead ↔ v = .dead := by
  cases v <;> constructor <;> intro h <;> first | rfl | cases h

private theorem above_alive_iff (v : Outcome) : (InfinitePass.Value.alive : Outcome) ≤ v ↔ v = .alive := by
  cases v <;> constructor <;> intro h <;> first | rfl | cases h

private theorem le_alive (v : Outcome) : v ≤ .alive := by
  cases v <;> rfl

private theorem lower_alive_iff (a b : Outcome) : WaitMinimax.lower a b = .alive ↔
    a = .alive ∧ b = .alive := by
  unfold WaitMinimax.lower
  split
  · rename_i h
    exact ⟨fun ha => ⟨ha, (above_alive_iff b).mp (ha ▸ h)⟩, And.left⟩
  · rename_i h
    exact ⟨fun hb => (h (hb.symm ▸ le_alive a)).elim, And.right⟩

private theorem upper_alive_iff (a b : Outcome) : WaitMinimax.upper a b = .alive ↔
    a = .alive ∨ b = .alive := by
  unfold WaitMinimax.upper
  split
  · rename_i h
    exact ⟨Or.inr, fun hab => hab.elim (fun ha => (above_alive_iff b).mp (ha ▸ h)) id⟩
  · rename_i h
    exact ⟨Or.inl, fun hab => hab.elim id (fun hb => (h (hb.symm ▸ le_alive a)).elim)⟩

/-- An Alive-only search at a bilateral wait can use the Alive predicates on
the exits. The neutral-Ko check and the full tie-break order are unnecessary. -/
theorem bilateral_alive_iff (g : Game B n) (s : Position B n) (turn : Side) (a d : Outcome) :
    WaitMinimax.value turn a d (attackDuty g s (some a)) = .alive ↔
      match turn with
      | .attack => a = .alive
      | .defense => a = .alive ∨ d = .alive := by
  cases turn <;>
    simp [WaitMinimax.value, lower_alive_iff, upper_alive_iff, adjudication_alive_iff] <;> grind

theorem dead_iff (tree : Continuation) : tree.value = .dead ↔ CanForce tree .attack .dead := by
  obtain ⟨⟨a, ha⟩, ⟨d, hd⟩⟩ := policy_saddle tree
  constructor
  · intro h
    exact ⟨a, fun other result played => (below_dead_iff _).mp (h ▸ ha other result played)⟩
  · rintro ⟨best, h⟩
    obtain ⟨result, played, _⟩ := result_exists_unique tree best d
    exact (below_dead_iff _).mp (h d result played ▸ hd best result played)

theorem alive_iff (tree : Continuation) : tree.value = .alive ↔ CanForce tree .defense .alive := by
  obtain ⟨⟨a, ha⟩, ⟨d, hd⟩⟩ := policy_saddle tree
  constructor
  · intro h
    exact ⟨d, fun other result played => (above_alive_iff _).mp (h ▸ hd other result played)⟩
  · rintro ⟨best, h⟩
    obtain ⟨result, played, _⟩ := result_exists_unique tree a best
    exact (above_alive_iff _).mp (h a result played ▸ ha best result played)

theorem ko_iff (tree : Continuation) :
    (∃ r order, tree.value = .ko r order) ↔
      ¬ CanForce tree .attack .dead ∧ ¬ CanForce tree .defense .alive := by
  rw [← dead_iff, ← alive_iff]
  cases tree.value <;> simp

private def openingExample (final : Option BoardResult) : Game Bool 1 where
  boards := [false, true]
  covers := by intro board; cases board <;> simp
  terminal board := if board then final else none
  place board turn _ := if board = false ∧ turn = .attack then some true else none

private theorem openingExample_changes (final : Option BoardResult) (board : Bool) :
    WaitBoard.PlacingChanges (openingExample final) board := by
  intro turn point
  cases board <;> cases turn <;> simp [openingExample]

/-- A one-sided obligation never assigns a board move to the defender.
On the second board neither side can move and the target survives. -/
example :
    let root := Core.initial false .defense 1
    (compileWithAttackDuty (openingExample none) (openingExample_changes none) .zero root).value = .alive := by
  decide +kernel

/-- The same attack opening can kill when its destination is a physical Dead terminal. -/
example :
    let root := Core.initial false .defense 1
    (compileWithAttackDuty (openingExample (some .dead))
      (openingExample_changes (some .dead)) .zero root).value = .dead := by
  decide +kernel

end Golver.GameModel.WaitAttackDuty
