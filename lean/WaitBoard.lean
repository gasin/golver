import WaitHistory

namespace Golver.GameModel.WaitBoard

/-! The two waiting phases on a physical board. The condition on placement
    is local to the board in question. It deliberately excludes abstract games
    that permit a board play to leave that same board unchanged. -/

variable {Board : Type} {points : Nat}

/-- At this board every legal placement changes the board. -/
def PlacingChanges (g : Game Board points) (b : Board) : Prop :=
  ∀ t p, g.place b t p ≠ some b

/-- The physical effect of passing on a continuing board with changing placements. -/
def passed (s : State Board points) : State Board points :=
  ⟨Core.initial s.core.board s.core.turn.opponent points,
   s.resources.add (s.core.resourceChange .pass),
   s.history ++ [⟨s.core, s.resources, .pass⟩]⟩

section
variable [DecidableEq Board]

theorem advance_pass {g : Game Board points} {s : State Board points}
    (openBoard : g.terminal s.core.board = none) (changes : PlacingChanges g s.core.board) :
    g.advanceContinuing s .pass = some (.next (passed s)) := by
  have clean : (Vector.ofFn fun p : Fin points =>
      decide (g.place s.core.board s.core.turn.opponent p = some s.core.board)) =
      Vector.replicate points false := by
    apply Vector.ext
    intro i hi
    simpa using changes s.core.turn.opponent ⟨i, hi⟩
  simp [Game.advanceContinuing, Game.boardAfter, openBoard]
  change (⟨⟨s.core.board, s.core.turn.opponent,
    Vector.ofFn (fun p : Fin points => decide (g.place s.core.board s.core.turn.opponent p = some s.core.board))⟩,
    _, _⟩ : State Board points) = _
  rw [clean]
  rfl

end

/-- Physical pass-only histories retain every move; this function assumes the
    board continues and does not decide whether a prior mixed cycle ended play. -/
def followPasses (s : State Board points) : Nat → State Board points
  | 0 => s
  | n + 1 => passed (followPasses s n)

@[simp] private theorem follow_board (s : State Board points) (n : Nat) :
    (followPasses s n).core.board = s.core.board := by
  induction n with
  | zero => rfl
  | succ n ih => exact ih

theorem follow_transition [DecidableEq Board] {g : Game Board points} {s : State Board points}
    (openBoard : g.terminal s.core.board = none) (changes : PlacingChanges g s.core.board)
    (n : Nat) :
    g.advanceContinuing (followPasses s n) .pass = some (.next (followPasses s (n+1))) :=
  advance_pass (by simpa only [follow_board] using openBoard)
    (by simpa only [follow_board] using changes)

/-- Observable data for the next physical move, prior to the history-dependent
    cycle/tie-break check. -/
def frame (s : State Board points) := (s.core, s.resources)

private theorem two_pass_frame (s : State Board points) :
    frame (passed (passed s)) =
      (Core.initial s.core.board s.core.turn points, s.resources) := by
  cases s with
  | mk c r h =>
    cases c with
    | mk b t k =>
      cases t <;> cases r <;>
        simp [frame, passed, Core.initial, Side.opponent, Core.resourceChange, Resources.add] <;> omega

/-- The first repeated core after two clean passes is the starting core, and
    its original resource balance survives the pair. The two freshness
    hypotheses are precisely the guards for advancing twice before any earlier
    mixed cycle or ordinary revisit stops this sequence. -/
theorem enter_clean_wait [DecidableEq Board] {g : Game Board points} {s : State Board points}
    (openBoard : g.terminal s.core.board = none)
    (changes : PlacingChanges g s.core.board)
    (clean : s.core.koBan = Vector.replicate points false)
    (fresh : s.revisit = none) (otherFresh : (passed s).revisit = none) :
    g.advance s .pass = some (.next (passed s)) ∧
    g.advance (passed s) .pass = some (.next (passed (passed s))) ∧
    (passed (passed s)).revisit = some ⟨s.core, s.resources, .pass⟩ := by
  constructor
  · simpa [Game.advance, openBoard, fresh] using advance_pass openBoard changes
  constructor
  · have nextOpen : g.terminal (passed s).core.board = none := openBoard
    simpa [Game.advance, nextOpen, otherFresh] using
      advance_pass (s := passed s) nextOpen changes
  · have ec := congrArg Prod.fst (two_pass_frame s)
    have same : (passed (passed s)).core = s.core := by
      change (passed (passed s)).core = Core.initial s.core.board s.core.turn points at ec
      rw [ec]
      cases s with
      | mk c r h => cases c with | mk b t k => simp_all [Core.initial]
    unfold State.revisit at fresh ⊢
    rw [same]
    change List.find? (fun e : HistoryEntry Board points => decide (e.core = s.core))
      ((s.history ++ [⟨s.core, s.resources, .pass⟩]) ++ [_]) = _
    simp [List.append_assoc, List.find?_append, fresh]

/-- Two or more passes in complete pairs recover the initial resource balance,
    and recover the core with its ko bans cleared. -/
theorem positive_even_frame (s : State Board points) (n : Nat) :
    frame (followPasses s (2*n+2)) =
      (Core.initial s.core.board s.core.turn points, s.resources) := by
  induction n with
  | zero => exact two_pass_frame s
  | succ n ih =>
    rw [show 2 * (n+1)+2 = (2*n+2)+2 by omega]
    change frame (passed (passed (followPasses s (2*n+2)))) = _
    rw [two_pass_frame]
    have ec := congrArg Prod.fst ih
    have er := congrArg Prod.snd ih
    change (followPasses s (2*n+2)).core = Core.initial s.core.board s.core.turn points at ec
    change (followPasses s (2*n+2)).resources = s.resources at er
    rw [ec, er]
    rfl

theorem odd_frame (s : State Board points) (n : Nat) :
    frame (followPasses s (2*n+1)) = frame (passed s) := by
  cases n with
  | zero => rfl
  | succ n =>
    rw [show 2*(n+1)+1 = (2*n+2)+1 by omega]
    change frame (passed (followPasses s (2*n+2))) = frame (passed s)
    have ep := positive_even_frame s n
    have ec := congrArg Prod.fst ep
    have er := congrArg Prod.snd ep
    change (followPasses s (2*n+2)).core = Core.initial s.core.board s.core.turn points at ec
    change (followPasses s (2*n+2)).resources = s.resources at er
    cases s with
    | mk c r h =>
      cases c with
      | mk b side bans =>
        unfold frame passed
        rw [ec, er]
        cases side <;> rfl

/-- Forget only the history of a physical step, retaining every board terminal
    and the complete core and resource balance of a continuing result. -/
def stepFrame (result : AdvanceResult Board points) : Sum BoardResult (Core Board points × Resources) :=
  match result with
  | .done value => .inl value
  | .next state => .inr (frame state)

theorem same_exits [DecidableEq Board] (g : Game Board points) {s t : State Board points}
    (same : frame s = frame t) (m : Move points) :
    (g.advanceContinuing s m).map stepFrame = (g.advanceContinuing t m).map stepFrame := by
  cases s with
  | mk c r h =>
    cases t with
    | mk c' r' h' =>
      simp only [frame, Prod.mk.injEq] at same
      obtain ⟨rfl, rfl⟩ := same
      cases board : g.boardAfter c m with
      | none => simp [Game.advanceContinuing, board]
      | some b =>
        cases term : g.terminal b <;>
          simp [Game.advanceContinuing, board, term, stepFrame, frame]

private theorem follow_add (s : State Board points) (m n : Nat) :
    followPasses s (m + n) = followPasses (followPasses s m) n := by
  induction n with
  | zero => rfl
  | succ n ih => exact congrArg passed ih

private def waitStart (b : WaitHistory.Block Board points) (h : List (HistoryEntry Board points)) :
    State Board points :=
  ⟨Core.initial b.board b.first points, b.entry, h⟩

private theorem physical_pair (b : WaitHistory.Block Board points)
    (h : List (HistoryEntry Board points)) :
    followPasses (waitStart b h) 2 = waitStart b (h ++ b.pair) := by
  have ext {x y : State Board points} (same : frame x = frame y) (hist : x.history = y.history) :
      x = y := by
    cases x; cases y; simp only [frame, Prod.mk.injEq] at same
    obtain ⟨rfl, rfl⟩ := same
    simp_all
  apply ext
  · exact two_pass_frame (waitStart b h)
  · change (h ++ [b.firstPass]) ++ [b.reply] = h ++ b.pair
    rw [List.append_assoc]
    rfl

/-- The actual chronological records of any finite stay in a clean block are
    exactly its uncompressed history, also when departing on the other phase.
    Combined with `WaitHistory.observe_compression`, this links physical passes
    to the earliest-entry and mixed-revisit invariants of the normalized history. -/
theorem physical_block (b : WaitHistory.Block Board points) (h : List (HistoryEntry Board points)) :
    (followPasses ⟨Core.initial b.board b.first points, b.entry, h⟩
      (2 * (b.extraPairs + 1) + b.pending.toNat)).history = h ++ b.history true := by
  change (followPasses (waitStart b h) _).history = _
  cases b with
  | mk board first r pairs pending =>
    induction pairs generalizing h with
    | zero =>
      rw [show 2 * (0 + 1) + pending.toNat = 2 + pending.toNat by rfl, follow_add, physical_pair]
      cases pending <;> simp [followPasses, passed, waitStart, WaitHistory.Block.history,
        WaitHistory.Block.tailPass, WaitHistory.Block.pair, List.append_assoc] <;> rfl
    | succ pairs ih =>
      let prev : WaitHistory.Block Board points := ⟨board, first, r, pairs, pending⟩
      let next : WaitHistory.Block Board points := ⟨board, first, r, pairs+1, pending⟩
      change (followPasses (waitStart next h) (2 * (pairs+2) + pending.toNat)).history =
        h ++ next.history true
      have step : next.history true = next.pair ++ prev.history true := rfl
      rw [show 2 * (pairs+2) + pending.toNat = 2 + (2 * (pairs+1) + pending.toNat) by omega,
        follow_add, physical_pair, step, ← List.append_assoc]
      exact ih (h ++ next.pair)

end Golver.GameModel.WaitBoard
