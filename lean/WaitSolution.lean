import WaitAttackDuty

namespace Golver.GameModel.WaitSolution

open InfinitePass (Score)
open WaitCompile WaitComposition WaitStrategies

variable {B : Type} {n : Nat} [DecidableEq B]

/-- Scores are ordered from the defender's point of view. -/
def AtLeastFor (side : Side) (candidate reference : Score) : Prop :=
  match side with
  | .attack => candidate ≤ reference
  | .defense => reference ≤ candidate

private theorem atLeast_refl (side : Side) (q : Score) : AtLeastFor side q q := by
  cases side <;> exact Std.le_refl q

private theorem atLeast_trans (side : Side) {a b c : Score} :
    AtLeastFor side a b → AtLeastFor side b c → AtLeastFor side a c := by
  cases side with
  | attack => exact Std.le_trans
  | defense => exact fun h₁ h₂ => Std.le_trans h₂ h₁

private theorem atLeast_antisymm (side : Side) {a b : Score} :
    AtLeastFor side a b → AtLeastFor side b a → a = b := by
  cases side with
  | attack => exact Std.le_antisymm
  | defense => exact fun h₁ h₂ => Std.le_antisymm h₂ h₁

private theorem best_pair (side : Side) (a b : Outcome) :
    let q := ((Stage.board side).value a b).score
    (AtLeastFor side q a.score ∧ AtLeastFor side q b.score) ∧
      (q = a.score ∨ q = b.score) := by
  by_cases ab : a ≤ b
  · cases side <;>
      simp [Stage.value, WaitMinimax.lower, WaitMinimax.upper, AtLeastFor,
        InfinitePass.Value.score_le_iff, ab, Std.le_refl]
  · have ba : b ≤ a := (show a ≤ b ∨ b ≤ a from Std.le_total).resolve_left ab
    cases side <;>
      simp [Stage.value, WaitMinimax.lower, WaitMinimax.upper, AtLeastFor,
        InfinitePass.Value.score_le_iff, ab, ba, Std.le_refl]

def BestOf (turn : Side) (options : List (Move n × Continuation)) (q : Score) : Prop :=
  (∀ choice ∈ options, AtLeastFor turn q choice.2.value.score) ∧
    ∃ choice ∈ options, q = choice.2.value.score

/-- The root optimum is attained by at least one legal choice, including in
puzzles where the only legal move at the root is pass. -/
theorem firstChoices_best (choices : FirstChoices n) (turn : Side) :
    BestOf turn choices.moves (choices.tree turn).value.score := by
  rcases choices with ⟨plays, passed⟩
  induction plays with
  | nil =>
    exact ⟨fun choice h => by
      have same : choice = (.pass, passed) := List.mem_singleton.mp h
      subst choice
      exact atLeast_refl turn _, ⟨(.pass, passed), by simp [FirstChoices.moves], rfl⟩⟩
  | cons head tail ih =>
    let rest : FirstChoices n := ⟨tail, passed⟩
    let first : Move n × Continuation := (.play head.1, head.2)
    let q := ((Stage.board turn).value first.2.value (rest.tree turn).value).score
    change BestOf turn (first :: rest.moves) q
    obtain ⟨⟨front, back⟩, winner⟩ := best_pair turn first.2.value (rest.tree turn).value
    obtain ⟨others, ⟨choice, member, rank⟩⟩ := ih
    constructor
    · intro move h
      rcases List.mem_cons.mp h with rfl | inRest
      · exact front
      · exact atLeast_trans turn back (others move inRest)
    · rcases winner with h | h
      · exact ⟨first, by simp, h⟩
      · exact ⟨choice, List.mem_cons_of_mem _ member, h.trans rank⟩

/-- In particular, permuting the candidates leaves the best score unchanged. -/
theorem best_independent_of_order {turn : Side} {left right : List (Move n × Continuation)}
    (same : ∀ x, x ∈ left ↔ x ∈ right) {a b : Score}
    (ha : BestOf turn left a) (hb : BestOf turn right b) : a = b := by
  obtain ⟨l, hl, eqL⟩ := ha.2
  obtain ⟨r, hr, eqR⟩ := hb.2
  exact atLeast_antisymm turn (eqR ▸ ha.1 r ((same r).mpr hr))
    (eqL ▸ hb.1 l ((same l).mp hl))

/-- Lists all score-preserving first moves. Ko ties are decided by their full
comparison, including both consumption orders. -/
def correctMoves (choices : FirstChoices n) (turn : Side) : List (Move n) :=
  let best := (choices.tree turn).value
  (choices.moves.filter fun choice => choice.2.value.compare best == .eq).map Prod.fst

theorem correctMoves_spec (choices : FirstChoices n) (turn : Side) (m : Move n) :
    m ∈ correctMoves choices turn ↔
      ∃ t, (m, t) ∈ choices.moves ∧ t.value.score = (choices.tree turn).value.score := by
  constructor
  · intro h
    obtain ⟨⟨_, t⟩, member, rfl⟩ := List.mem_map.mp h
    obtain ⟨legal, tied⟩ := List.mem_filter.mp member
    exact ⟨t, legal, (InfinitePass.Value.score_eq_iff ..).mpr (by simpa using tied)⟩
  · rintro ⟨t, legal, tied⟩
    apply List.mem_map.mpr
    exact ⟨(m, t), List.mem_filter.mpr ⟨legal,
      by simpa using (InfinitePass.Value.score_eq_iff ..).mp tied⟩, rfl⟩

theorem correctMoves_nonempty (choices : FirstChoices n) (turn : Side) :
    ∃ m, m ∈ correctMoves choices turn := by
  obtain ⟨⟨m, t⟩, legal, tied⟩ := (firstChoices_best choices turn).2
  exact ⟨m, (correctMoves_spec choices turn m).mpr ⟨t, legal, tied.symm⟩⟩

theorem correctMoves_independent_of_order {left right : FirstChoices n} (turn : Side)
    (same : ∀ x, x ∈ left.moves ↔ x ∈ right.moves) (m : Move n) :
    m ∈ correctMoves left turn ↔ m ∈ correctMoves right turn := by
  have rank := best_independent_of_order same (firstChoices_best left turn) (firstChoices_best right turn)
  rw [correctMoves_spec, correctMoves_spec, rank]
  constructor
  · rintro ⟨t, mem, tied⟩
    exact ⟨t, (same (m, t)).mp mem, tied⟩
  · rintro ⟨t, mem, tied⟩
    exact ⟨t, (same (m, t)).mpr mem, tied⟩

/-- The root score and the entire set of score-preserving moves. An already
terminal board returns its terminal value and an empty move list. -/
def solve (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) : Outcome × List (Move n) :=
  match h : g.terminal root.board with
  | some value => (.ofBoardResult value, [])
  | none =>
    let choices := compileFirstChoices g changes external root h
    ((choices.tree root.turn).value, correctMoves choices root.turn)

theorem solve_value (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) :
    (solve g changes external root).1 = (compileWithAttackDuty g changes external root).value := by
  unfold solve
  split
  · rename_i value h
    exact (compileWithAttackDuty_terminal g changes external root value h).symm
  · rename_i h
    change ((compileFirstChoices g changes external root h).tree root.turn).value = _
    rw [compileFirstChoices_tree]

theorem solve_moves (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) (openBoard : g.terminal root.board = none) :
    (solve g changes external root).2 =
      correctMoves (compileFirstChoices g changes external root openBoard) root.turn := by
  unfold solve
  split
  · rename_i _ h
    cases h.symm.trans openBoard
  · rfl

/-- A correct first move is legal and admits continuation strategies that
guarantee the reported root score from both sides. -/
theorem correct_move_guarantees (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) (openBoard : g.terminal root.board = none)
    (m : Move n) :
    let choices := compileFirstChoices g changes external root openBoard
    let q := (compileWithAttackDuty g changes external root).value.score
    m ∈ correctMoves choices root.turn ↔
      ∃ t, (m, t) ∈ choices.moves ∧ WaitAttackDuty.Guarantees t q := by
  intro choices q
  have eq : (choices.tree root.turn).value.score = q := by
    change ((compileFirstChoices g changes external root openBoard).tree root.turn).value.score = q
    rw [compileFirstChoices_tree]
  rw [correctMoves_spec, eq]
  constructor
  · rintro ⟨t, legal, tied⟩
    exact ⟨t, legal, tied ▸ WaitAttackDuty.guarantees_value t⟩
  · rintro ⟨t, legal, guarantees⟩
    exact ⟨t, legal, (WaitAttackDuty.guarantees_eq t q guarantees).symm⟩

/-- After any rejected legal first move the opponent can force a strictly
worse score for the first mover, against all its continuation policies. -/
theorem rejected_move_has_refutation (choices : FirstChoices n) (turn : Side)
    (m : Move n) (t : Continuation) (legal : (m, t) ∈ choices.moves)
    (rejected : m ∉ correctMoves choices turn) :
    let q := (choices.tree turn).value.score
    match turn with
    | .attack => ∃ d : Policy t .defense, ∀ a result, Plays t a d result → ¬ result.pay.score ≤ q
    | .defense => ∃ a : Policy t .attack, ∀ d result, Plays t a d result → ¬ q ≤ result.pay.score := by
  intro q
  have best := (firstChoices_best choices turn).1 (m, t) legal
  have worse : ¬ AtLeastFor turn t.value.score q := by
    intro tied
    apply rejected
    exact (correctMoves_spec choices turn m).mpr ⟨t, legal, atLeast_antisymm turn tied best⟩
  obtain ⟨⟨attack, ha⟩, ⟨defense, hd⟩⟩ := policy_saddle t
  cases turn with
  | attack => exact ⟨defense, fun a result played le =>
      worse (Std.le_trans ((InfinitePass.Value.score_le_iff ..).mpr (hd a result played)) le)⟩
  | defense => exact ⟨attack, fun d result played le =>
      worse (Std.le_trans le ((InfinitePass.Value.score_le_iff ..).mpr (ha d result played)))⟩

/-- Score annotations for a compiled continuation. The checker independently
checks both child annotations and the rule of the current node. -/
inductive Certificate where
  | leaf (value : Outcome)
  | node (value : Outcome) (left right : Certificate)

def Certificate.value : Certificate → Outcome
  | .leaf value | .node value _ _ => value

def Certificate.check : Continuation → Certificate → Bool
  | .leaf v, .leaf claim => decide (v = claim)
  | .node stage left right, .node claim l r =>
    (check left l && check right r) && decide (stage.value l.value r.value = claim)
  | _, _ => false

def Certificate.issue : Continuation → Certificate
  | .leaf v => .leaf v
  | .node stage left right =>
    let l := issue left
    let r := issue right
    .node (stage.value l.value r.value) l r

theorem Certificate.check_sound {tree : Continuation} {cert : Certificate}
    (accepted : check tree cert = true) : cert.value = tree.value := by
  induction tree generalizing cert with
  | leaf v =>
    cases cert with
    | leaf claim => exact (of_decide_eq_true accepted).symm
    | node => contradiction
  | node stage left right ihL ihR =>
    cases cert with
    | leaf => contradiction
    | node claim l r =>
      simp only [check, Bool.and_eq_true, decide_eq_true_eq] at accepted
      rcases accepted with ⟨⟨hl, hr⟩, hv⟩
      change claim = stage.value left.value right.value
      calc
        claim = stage.value l.value r.value := hv.symm
        _ = stage.value left.value right.value := by rw [ihL hl, ihR hr]

theorem Certificate.issue_checks (tree : Continuation) : check tree (issue tree) = true := by
  induction tree with
  | leaf => simp [check, issue]
  | node stage left right hl hr => simp [check, issue, hl, hr]

/-- The checker certifies both strategy guarantees at the claimed score. -/
theorem Certificate.check_guarantees {tree : Continuation} {cert : Certificate}
    (accepted : check tree cert = true) : WaitAttackDuty.Guarantees tree cert.value.score := by
  rw [check_sound accepted]
  exact WaitAttackDuty.guarantees_value tree

private inductive ExampleBoard where
  | openGame | captured | safe
  deriving DecidableEq

private def exampleGame : Game ExampleBoard 2 where
  boards := [.openGame, .captured, .safe]
  covers b := by cases b <;> simp
  terminal
    | .openGame => none
    | .captured => some .dead
    | .safe => some .alive
  place b t p :=
    if b = .openGame ∧ p = 0 then
      some (if t = .attack then .captured else .safe)
    else none

private theorem exampleGame_changes (b : ExampleBoard) : WaitBoard.PlacingChanges exampleGame b := by
  intro turn point
  cases b <;> cases turn <;> simp [exampleGame]

/-- Attack can capture at 0. Pass lets the defender live; point 1 is illegal. -/
example : solve exampleGame exampleGame_changes .zero (Core.initial .openGame .attack 2) =
    (.dead, [.play 0]) := by decide +kernel

/-- Comparison-equivalent presentations of a Ko keep both first moves. -/
example :
    let x := InfinitePass.Value.ko .zero ⟨[.infinite .attack], []⟩
    let y := InfinitePass.Value.ko .zero ⟨[.once .attack, .infinite .defense], []⟩
    let choices : FirstChoices 2 := ⟨[(0, .leaf x), (1, .leaf y)], .leaf .dead⟩
    correctMoves choices .defense = [.play 0, .play 1] := by decide +kernel

example : Certificate.check (.leaf .alive) (.leaf .dead) = false := by decide

end Golver.GameModel.WaitSolution
