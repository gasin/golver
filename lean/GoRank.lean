import GoArena
import OmegaRank

/-! A terminating finite-memory reference rule on the full continuing Go graph.
Finite board endings have extreme ranks, while the supplied finite monitor
can label a nonterminal observation with any rank, including either extreme. -/
namespace Golver.GameModel.GoRank

open Golver OmegaGame GoArena
variable {B : Type} {n k z : Nat} [DecidableEq B]

/-- There are z configurable intermediate grades. Physical board terminals keep their
respective extreme grades, even after absorption. -/
def terminalGrade (z : Nat) : BoardResult → Fin (z+2)
  | .dead => 0
  | .alive => Fin.last (z+1)

abbrev Grades (B : Type) (n k z : Nat) := Core B n → Fin k → Fin (z+2)

def label (classify : Grades B n k z) (v : Vertex B n k) : Fin (z+2) :=
  match v.1 with
  | .terminal r => terminalGrade z r
  | .live c => classify c v.2

/-- Exact state valuation by finite threshold tests. The monitor is initialized
by the caller; supplying finite memory is part of choosing a ranking rule. -/
def solve (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) : Fin (z+2) :=
  OmegaRank.solve (compile g update) (label classify ∘ decode g) (encode g (initial g s mem))

private def observed (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) (moves : Nat → Move n) (i : Nat) : Fin (z+2) :=
  ((follow g update s mem moves i).map (label classify)).getD 0

/-- Every legal stream, with arbitrary recurrent play, has the grade visited
arbitrarily late that is highest on this scale. Legality avoids the dummy
value used by the private observer on an invalid stream. -/
noncomputable def score (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) (moves : Nat → Move n)
    (_legal : ContinuingPlay.Legal g s moves) : Fin (z+2) :=
  OmegaOutcome.grade (observed g update classify s mem moves)

private theorem score_agrees (g : Game B n) (update : Monitor B n k)
    (classify : Grades B n k z) (s : State B n) (mem : Fin k) (moves : Nat → Move n)
    (legal : ContinuingPlay.Legal g s moves) (x : Nat → Fin (vertices g k).length)
    (seen : ∀ i, follow g update s mem moves i = some (decode g (x i))) :
    score g update classify s mem moves legal = OmegaOutcome.grade (fun i => label classify (decode g (x i))) := by
  unfold score
  congr 1
  funext i
  simp [observed, seen i]

/-- A subsequently reached board terminal fixes the entire physical play's
score irrespective of previous cycles, observed resources and later intentions. -/
theorem score_of_terminal (g : Game B n) (update : Monitor B n k)
    (classify : Grades B n k z) (s : State B n) (mem : Fin k) (moves : Nat → Move n)
    (legal : ContinuingPlay.Legal g s moves) (r : BoardResult) (cut : Nat)
    (reached : ContinuingPlay.run g s moves cut = some (.done r)) :
    score g update classify s mem moves legal = terminalGrade z r := by
  have ended (j) (late : cut ≤ j) : ContinuingPlay.run g s moves j = some (.done r) := by
    induction late with
    | refl => exact reached
    | step _ ih => simp [ContinuingPlay.run,ih]
  apply OmegaOutcome.grade_eventually_constant _ _ cut
  intro j later
  have h := follow_projects g update s mem moves j
  rw [ended _ later] at h
  cases f : follow g update s mem moves j with
  | none => simp [f] at h
  | some v =>
    have terminal : v.1 = .terminal r := Option.some.inj (by simpa [f,observe] using h)
    simp [observed,f,label,terminal]

/-- Strategies are realized as physical moves via GoArena.policyMove.
Their respective inequalities hold on all legal streams, with no first-revisit
stopping rule and no restriction on how the opponent chooses future moves. -/
theorem physical_saddle (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) :
    let r := solve g update classify s mem
    (∃ d : Policy (compile g update), ∀ moves (h : ContinuingPlay.Legal g s moves),
      Obeys g update s mem true d moves → r ≤ score g update classify s mem moves h) ∧
    (∃ a : Policy (compile g update), ∀ moves (h : ContinuingPlay.Legal g s moves),
      Obeys g update s mem false a moves → score g update classify s mem moves h ≤ r) := by
  obtain ⟨⟨d,hd⟩,⟨a,ha⟩⟩ := OmegaRank.saddle (compile g update) (label classify ∘ decode g)
    (encode g (initial g s mem))
  constructor
  · refine ⟨d, fun moves h obeys => ?_⟩
    obtain ⟨x, path, plays, seen⟩ := follows_of_obeys g update s mem true d moves h obeys
    rw [score_agrees g update classify s mem moves h x seen]
    exact hd x path.1 plays
  · refine ⟨a, fun moves h obeys => ?_⟩
    obtain ⟨x, path, plays, seen⟩ := follows_of_obeys g update s mem false a moves h obeys
    rw [score_agrees g update classify s mem moves h x seen]
    exact ha x path.1 plays

/-- Opposing guaranteeing physical policies have a legal match at the exact
computed grade. In particular, the physical inequalities are nonvacuous. -/
theorem attained (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) :
    ∃ moves, ∃ h : ContinuingPlay.Legal g s moves, score g update classify s mem moves h =
      solve g update classify s mem := by
  obtain ⟨⟨d,hd⟩,⟨a,ha⟩⟩ := physical_saddle g update classify s mem
  obtain ⟨moves, legal, od, oa, _⟩ := realize_match g update s mem d a
  exact ⟨moves, legal, Fin.le_antisymm (ha moves legal oa) (hd moves legal od)⟩

/-- The terminal value is also the result of the finite state solver when
the input board has already reached a physical terminal. -/
theorem solve_of_terminal (g : Game B n) (update : Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) (r : BoardResult) (terminal : g.terminal s.core.board = some r) :
    solve g update classify s mem = terminalGrade z r := by
  obtain ⟨moves,legal,att⟩ := attained g update classify s mem
  rw [← att]
  exact score_of_terminal g update classify s mem moves legal r 0 (by simp [ContinuingPlay.run,terminal])

section
/- A one-point, two-board regression. The attacker's only placement gives
the defender an Alive terminal. Passing instead can keep the game cycling
between the two intermediate grades. -/
private def onePoint : Game Bool 1 where
  boards := [false,true]
  covers := by intro b; cases b <;> simp
  terminal b := if b then some .alive else none
  place b s _ := if b = false ∧ s = .attack then some true else none

private def grades : Grades Bool 1 1 2 := fun c _ => if c.turn = .attack then 1 else 2
private def update : Monitor Bool 1 1 := fun _ _ _ => 0

/-- Optimal passes can avoid the immediately available Alive result. The
same solver returns Alive at the terminal board. -/
theorem one_point_outcomes :
    solve onePoint update grades (State.initial (Core.initial false .attack 1)) 0 = 2 ∧
    solve onePoint update grades (State.initial (Core.initial true .defense 1)) 0 = 3 := by
  constructor
  · decide +kernel
  · apply solve_of_terminal (r := .alive)
    rfl

end
end Golver.GameModel.GoRank
