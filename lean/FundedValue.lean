import FundedArena
import GoRank

/-! The ordered value of a funded Go position. A rule supplies the finite
observation memory and the live grades. The payoff of an infinite play is
the highest grade it sees infinitely often. The value is computed by the
finite Büchi threshold solver for the chosen initial stock. -/
namespace Golver.GameModel.FundedValue

open Golver OmegaGame
variable {B : Type} {n k z : Nat} [DecidableEq B]

/-- A live grade can use the current stock as well as the board and memory.
The two absorbing board results always receive their respective extreme grades. -/
abbrev Grades (B : Type) (n k z : Nat) :=
  Core B n → Fin k → ResourceBudget.Stock → Fin (z+2)

def label (classify : Grades B n k z) (v : FundedArena.Vertex B n k) : Fin (z+2) :=
  match v.1.1 with
  | .terminal r => GoRank.terminalGrade z r
  | .live c => classify c v.1.2 v.2

def solve (g : Game B n) (update : FundedArena.Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) (stock : ResourceBudget.Stock) : Fin (z+2) :=
  OmegaRank.solve (FundedArena.compile g stock update)
    (label classify ∘ FundedArena.decode g k stock) (FundedArena.start g stock s mem)

/-- The defender guarantees at least this grade and the attacker guarantees
at most this grade against every reply on the funded graph. -/
def IsValue (g : Game B n) (update : FundedArena.Monitor B n k) (classify : Grades B n k z)
    (s : State B n) (mem : Fin k) (stock : ResourceBudget.Stock) (r : Fin (z+2)) : Prop :=
  let arena := FundedArena.compile g stock update
  let initial := FundedArena.start g stock s mem
  let score := fun x => OmegaOutcome.grade (fun i => label classify (FundedArena.decode g k stock (x i)))
  (∃ d : Policy arena, ∀ x, x 0 = initial → Follows arena true d x → r ≤ score x) ∧
  (∃ a : Policy arena, ∀ x, x 0 = initial → Follows arena false a x → score x ≤ r)

theorem solve_isValue (g : Game B n) (update : FundedArena.Monitor B n k)
    (classify : Grades B n k z) (s : State B n) (mem : Fin k) (stock : ResourceBudget.Stock) :
    IsValue g update classify s mem stock (solve g update classify s mem stock) :=
  OmegaRank.saddle _ _ _

/-- Matching one candidate's defending policy with the other's attacking
policy bounds the first candidate by the second. -/
private theorem le_of_isValue (g : Game B n) (update : FundedArena.Monitor B n k)
    (classify : Grades B n k z) (s : State B n) (mem : Fin k) (stock : ResourceBudget.Stock)
    {r q : Fin (z+2)} (hr : IsValue g update classify s mem stock r)
    (hq : IsValue g update classify s mem stock q) : r ≤ q := by
  obtain ⟨d, hd⟩ := hr.1
  obtain ⟨a, ha⟩ := hq.2
  let arena := FundedArena.compile g stock update
  let initial := FundedArena.start g stock s mem
  let x := matchPath arena d a initial
  obtain ⟨fd, fa⟩ := match_both arena d a initial
  exact Nat.le_trans (hd x rfl fd) (ha x rfl fa)

theorem isValue_iff (g : Game B n) (update : FundedArena.Monitor B n k)
    (classify : Grades B n k z) (s : State B n) (mem : Fin k)
    (stock : ResourceBudget.Stock) (r : Fin (z+2)) :
    IsValue g update classify s mem stock r ↔ r = solve g update classify s mem stock := by
  have solved := solve_isValue g update classify s mem stock
  constructor
  · intro h
    exact Fin.le_antisymm (le_of_isValue _ _ _ _ _ _ h solved) (le_of_isValue _ _ _ _ _ _ solved h)
  · rintro rfl
    exact solved

/-- The uniquely determined family covers every finite initial stock. The
memory and number of distinguishable grades can both grow with the endowment,
for instance when observing the entire sequence of funded actions. -/
theorem profile_iff (g : Game B n) (s : State B n)
    (memorySize gradeCount : ResourceBudget.Stock → Nat)
    (update : (b : ResourceBudget.Stock) → FundedArena.Monitor B n (memorySize b))
    (classify : (b : ResourceBudget.Stock) → Grades B n (memorySize b) (gradeCount b))
    (mem : (b : ResourceBudget.Stock) → Fin (memorySize b))
    (profile : (b : ResourceBudget.Stock) → Fin (gradeCount b + 2)) :
    (∀ b, IsValue g (update b) (classify b) s (mem b) b (profile b)) ↔
      profile = fun b => solve g (update b) (classify b) s (mem b) b := by
  constructor
  · intro h
    funext b
    exact (isValue_iff ..).1 (h b)
  · rintro rfl b
    exact solve_isValue ..

/-- Once a physical terminal has been reached, every legal continuation has
its extreme payoff, including plays with an arbitrary prefix. -/
theorem score_of_terminal (g : Game B n) (update : FundedArena.Monitor B n k)
    (classify : Grades B n k z) (stock : ResourceBudget.Stock)
    (x : Nat → Fin (FundedArena.vertices g k stock).length)
    (legal : ∀ i, x (i+1) ∈ (FundedArena.compile g stock update).next (x i))
    (cut : Nat) (r : BoardResult) (reached : (FundedArena.decode g k stock (x cut)).1.1 = .terminal r) :
    OmegaOutcome.grade (fun i => label classify (FundedArena.decode g k stock (x i))) =
      GoRank.terminalGrade z r := by
  apply OmegaOutcome.grade_eventually_constant _ _ cut
  intro j later
  have ended : (FundedArena.decode g k stock (x j)).1.1 = .terminal r := by
    induction later with
    | refl => exact reached
    | step _ ih => exact FundedArena.terminal_next g stock update _ r ih _ (legal _)
  simp [label, ended]

theorem solve_of_terminal (g : Game B n) (update : FundedArena.Monitor B n k)
    (classify : Grades B n k z) (s : State B n) (mem : Fin k)
    (stock : ResourceBudget.Stock) (r : BoardResult) (terminal : g.terminal s.core.board = some r) :
    solve g update classify s mem stock = GoRank.terminalGrade z r := by
  let arena := FundedArena.compile g stock update
  let initial := FundedArena.start g stock s mem
  obtain ⟨d, a, attained⟩ := OmegaRank.optimal_play_exists arena
    (label classify ∘ FundedArena.decode g k stock) initial
  let x := matchPath arena d a initial
  have edges (i) := ((match_both arena d a initial).1 i).1
  have reached : (FundedArena.decode g k stock (x 0)).1.1 = .terminal r := by
    simp [x, matchPath, initial, FundedArena.decode_start, GoArena.initial, terminal]
  exact attained.symm.trans (score_of_terminal g update classify stock x edges 0 r reached)

/-- The other side can choose any first edge before a guaranteeing policy
acts, then follow that policy on all later turns. -/
private theorem path_after_edge (arena : Arena n) (who : Bool) (p : Policy arena)
    (i j : Fin n) (edge : j ∈ arena.next i) (turn : arena.defender i ≠ who) :
    ∃ x, x 0 = i ∧ x 1 = j ∧ Follows arena who p x := by
  let x : Nat → Fin n
    | 0 => i
    | t+1 => matchPath arena p p j t
  refine ⟨x,rfl,rfl,?_⟩
  intro t
  cases t with
  | zero => exact ⟨edge, fun h => (turn h).elim⟩
  | succ t =>
    obtain ⟨d,a⟩ := match_both arena p p j
    cases who
    · exact a t
    · exact d t

/-- A funded move to the mover's preferred physical terminal guarantees that
extreme grade for every live scoring rule and all subsequent replies. -/
theorem solve_of_winning_move (g : Game B n) (update : FundedArena.Monitor B n k)
    (classify : Grades B n k z) (s : State B n) (mem : Fin k) (stock : ResourceBudget.Stock)
    (r : BoardResult) (v : FundedArena.Vertex B n k) (ended : v.1.1 = .terminal r)
    (m : Move n) (legal : FundedArena.step g update (GoArena.initial g s mem,stock) m = some v)
    (turn : (FundedArena.compile g stock update).defender (FundedArena.start g stock s mem)
      = decide (r = .alive)) :
    solve g update classify s mem stock = GoRank.terminalGrade z r := by
  let arena := FundedArena.compile g stock update
  let root := FundedArena.start g stock s mem
  obtain ⟨j,edge,seen⟩ := (FundedArena.moves_exactly g stock update root v).2
    ⟨m, by simpa [root] using legal⟩
  obtain ⟨⟨d,hd⟩,⟨a,ha⟩⟩ := solve_isValue g update classify s mem stock
  cases r with
  | dead =>
    obtain ⟨x,hx,next,plays⟩ := path_after_edge arena true d root j edge (by simp [arena,root,turn])
    have value := score_of_terminal g update classify stock x (fun t => (plays t).1) 1 .dead
      (by rw [next,seen,ended])
    exact Fin.le_antisymm (value ▸ hd x hx plays) (Nat.zero_le _)
  | alive =>
    obtain ⟨x,hx,next,plays⟩ := path_after_edge arena false a root j edge (by simp [arena,root,turn])
    have value := score_of_terminal g update classify stock x (fun t => (plays t).1) 1 .alive
      (by rw [next,seen,ended])
    apply Fin.le_antisymm _ (value ▸ ha x hx plays)
    change (solve g update classify s mem stock).val ≤ z+1
    exact Nat.le_of_lt_succ (Fin.isLt _)

section

/-- A one-point abstract move graph. Playing first wins for that side. The
side to move is given a ban on the point in the initial core, so playing
immediately needs a threat. After a pass the other side can play freely. -/
def onePoint : Game (Option Bool) 1 where
  boards := [none, some false, some true]
  covers := by
    intro b
    cases b with
    | none => simp
    | some x => cases x <;> simp
  terminal b := b.map fun alive => if alive then .alive else .dead
  place b side _ := if b.isNone then some (some (decide (side = .defense))) else none

def ignoreMoves : FundedArena.Monitor B n 1 := fun _ _ _ _ => 0

/-- Both sides use the same live grade. The starting ko ban is specified
as part of this abstract test input, independently of a board history. -/
private def recaptureProfile (turn : Side) (stock : ResourceBudget.Stock) : Fin 3 :=
  let root := State.initial ⟨none, turn, Vector.replicate 1 true⟩
  solve onePoint ignoreMoves (z := 1) (fun _ _ _ => 1) root 0 stock

theorem recapture_needs_threat :
    recaptureProfile .defense ⟨0,0,0,0⟩ = 0 ∧
    recaptureProfile .defense ⟨0,0,1,0⟩ = 2 := by
  constructor <;> decide +kernel

private theorem funded_recapture_wins (turn : Side) :
    recaptureProfile turn ⟨0,0,1,1⟩ = if turn = .defense then 2 else 0 := by
  cases turn with
  | defense =>
    apply solve_of_winning_move (r := .alive) (m := .play 0)
      (v := ((.terminal .alive,0),⟨0,0,0,1⟩)) <;> rfl
  | attack =>
    apply solve_of_winning_move (r := .dead) (m := .play 0)
      (v := ((.terminal .dead,0),⟨0,0,1,0⟩)) <;> rfl

/-- Under the same game and scoring rule, changing only the starting turn
gives two incomparable position profiles. At empty stock the side to move
must pass; at one threat apiece the side to move can win immediately. -/
theorem recapture_profiles_incomparable :
    ¬ (∀ b, recaptureProfile .defense b ≤ recaptureProfile .attack b) ∧
    ¬ (∀ b, recaptureProfile .attack b ≤ recaptureProfile .defense b) := by
  constructor
  · intro h
    have bound := h ⟨0,0,1,1⟩
    rw [funded_recapture_wins, funded_recapture_wins] at bound
    contradiction
  · intro h
    have bound := h ⟨0,0,0,0⟩
    exact (by decide +kernel :
      ¬ recaptureProfile .attack ⟨0,0,0,0⟩ ≤ recaptureProfile .defense ⟨0,0,0,0⟩) bound

/-- On this board all available moves are passes. With empty stocks, they
carry no outside credit. The rule still assigns their infinite play a grade. -/
private def passOnly : Game Unit 0 where
  boards := [()]
  covers := by simp
  terminal _ := none
  place _ _ point := Fin.elim0 point

theorem dry_wait_depends_on_rule (q : Fin 4) :
    solve passOnly ignoreMoves (z := 2) (fun _ _ _ => q)
      (State.initial (Core.initial () .attack 0)) 0 ⟨0,0,0,0⟩ = q := by
  revert q
  decide +kernel

end
end Golver.GameModel.FundedValue
