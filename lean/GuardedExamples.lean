import GuardedValue

/-! An exact resource predicate for a root of the funded solver. The abstract
one-point game supplies the ko ban as input. All four initial stocks vary. -/
namespace Golver.GameModel.GuardedExamples

open Golver OmegaGame ResourceBudget FundedValue

def root : State (Option Bool) 1 :=
  State.initial ⟨none, .defense, Vector.replicate 1 true⟩

private def afterPass (b : Stock) : FundedArena.Vertex (Option Bool) 1 1 :=
  ((.live (Core.initial none .attack 1),0), {b with defensePass := b.defensePass - 1})

private theorem pass_forced {b : Stock} (zero : b.defenseThreat = 0) (m : Move 1)
    {w : FundedArena.Vertex (Option Bool) 1 1}
    (legal : FundedArena.step onePoint ignoreMoves (GoArena.initial onePoint root 0,b) m = some w) :
    w = afterPass b := by
  cases m with
  | pass => exact (Option.some.inj legal).symm
  | play pt =>
    have same : pt = 0 := Fin.ext (by omega)
    subst pt
    have denied : FundedArena.step onePoint ignoreMoves
        (GoArena.initial onePoint root 0,b) (.play 0) = none := by
      change ((if b.defenseThreat = 0 then none else some _) : Option Stock).bind _ = _
      simp [zero]
    simp [denied] at legal

private theorem no_threat (b : Stock) (zero : b.defenseThreat = 0)
    (grade : Grades (Option Bool) 1 1 z) :
    solve onePoint ignoreMoves grade root 0 b = GoRank.terminalGrade z .dead := by
  let arena := FundedArena.compile onePoint b ignoreMoves
  let i := FundedArena.start onePoint b root (0 : Fin 1)
  obtain ⟨d,guarantee⟩ := (solve_isValue onePoint ignoreMoves grade root 0 b).1
  let j := d.move i
  obtain ⟨m,first⟩ := (FundedArena.moves_exactly onePoint b ignoreMoves i _).1
    ⟨j,d.legal i,rfl⟩
  rw [FundedArena.decode_start] at first
  have firstState := pass_forced zero m first
  have turn : arena.defender j = false := by
    simp [arena,FundedArena.compile,firstState,afterPass,Core.initial]
  let dead : FundedArena.Vertex (Option Bool) 1 1 := ((.terminal .dead,0),(afterPass b).2)
  have finish : FundedArena.step onePoint ignoreMoves (afterPass b) (.play 0) = some dead := rfl
  obtain ⟨k,edge,seen⟩ := (FundedArena.moves_exactly onePoint b ignoreMoves j dead).2
    ⟨.play 0,firstState ▸ finish⟩
  let path : Nat → Fin (FundedArena.vertices onePoint 1 b).length
    | 0 => i
    | 1 => j
    | t+2 => matchPath arena d d k t
  have follows : Follows arena true d path := by
    intro t
    cases t with
    | zero => exact ⟨d.legal i,fun _ => rfl⟩
    | succ t =>
      cases t with
      | zero => exact ⟨edge,by simp [path,turn]⟩
      | succ t => exact (match_both arena d d k).1 t
  have ended := score_of_terminal onePoint ignoreMoves grade b path
    (fun t => (follows t).1) 2 .dead (show (FundedArena.decode onePoint 1 b k).1.1 = _ by rw [seen])
  exact Fin.le_antisymm (ended ▸ guarantee path rfl follows) (Nat.zero_le _)

/-- At this root defense needs exactly one initial threat, independently of
either pass stock, the attacking threat count, and the grade of infinite waits. -/
theorem one_threat (b : Stock) (grade : Grades (Option Bool) 1 1 z) :
    solve onePoint ignoreMoves grade root 0 b =
      GoRank.terminalGrade z (if b.defenseThreat = 0 then .dead else .alive) := by
  by_cases zero : b.defenseThreat = 0
  · simpa [zero] using no_threat b zero grade
  · simp only [zero, ↓reduceIte]
    apply solve_of_winning_move (m := .play 0)
      (v := ((.terminal .alive,0),{b with defenseThreat := b.defenseThreat-1}))
    · change ((if b.defenseThreat = 0 then none else some _) : Option Stock).bind _ = _
      simp [zero]
      rfl
    · change (FundedArena.compile onePoint b ignoreMoves).defender _ = true
      simp [FundedArena.compile,FundedArena.decode_start,GoArena.initial,root,onePoint,State.initial]
    · rfl

/-- The same symbolic profile answers every query on the stock-independent
move table. It covers the full domain without a stock cutoff. -/
theorem prepared_one_threat (prepared : GuardedValue.Prepared onePoint)
    (b : Stock) (grade : Grades (Option Bool) 1 1 z) :
    GuardedValue.solve prepared ignoreMoves grade root 0 b =
      GoRank.terminalGrade z (if b.defenseThreat = 0 then .dead else .alive) := by
  rw [GuardedValue.solve_eq,one_threat]

end Golver.GameModel.GuardedExamples
