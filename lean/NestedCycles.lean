import PhysicalPlay
import PlayNormalization

/-! A finite board game with two interleaved first-return candidates. A raw
legal continuation can finish an inner loop and then an outer loop. The
current stopping rule scores the inner loop immediately. -/
namespace Golver.GameModel.NestedCycles

open PhysicalPlay

inductive Board where
  | A | B | inner1 | inner2 | inner3 | outer1 | outer2
  deriving DecidableEq, Repr

/-- All placements change the board and have no immediate inverse. B is
shared by two directed cycles; point 0 enters the inner cycle, and point 1
resumes the outer one. -/
def game : Game Board 2 where
  boards := [.A, .B, .inner1, .inner2, .inner3, .outer1, .outer2]
  covers := by intro b; cases b <;> simp
  terminal _ := none
  place b _ p := match b, p.val with
    | .A, 0 | .inner3, 0 => some .B
    | .B, 0 => some .inner1
    | .inner1, 0 => some .inner2
    | .inner2, 0 => some .inner3
    | .B, 1 => some .outer1
    | .outer1, 0 => some .outer2
    | .outer2, 0 => some .A
    | _, _ => none

def start : State Board 2 := State.initial (Core.initial .A .attack 2)

/-- Ply 6 selects the outer edge at B, following its first return on ply 5. -/
def moves (k : Nat) : Move 2 := if k = 5 then .play 1 else .play 0

/-- Follow ordinary legal transitions without stopping on repeated cores. -/
def rawUnder (actions : Nat → Move 2) : Nat → Option (State Board 2)
  | 0 => some start
  | k+1 => do
    let s ← rawUnder actions k
    match ← game.advanceContinuing s (actions k) with
    | .done _ => none
    | .next t => some t

def rawAt := rawUnder moves

/-- All eight placements are legal; both returns match board, turn and ko
bans. Entry and exit of the inner loop are plies 1 and 5. Entry and exit of
the full enclosing sequence are plies 0 and 8. -/
theorem raw_nested_returns :
    (rawAt 0).map State.core = some (Core.initial .A .attack 2) ∧
    (rawAt 1).map State.core = some (Core.initial .B .defense 2) ∧
    (rawAt 5).map State.core = (rawAt 1).map State.core ∧
    (rawAt 8).map State.core = (rawAt 0).map State.core := by decide +kernel

private def live : Frame Board 2 → Bool
  | .live _ => true
  | _ => false

private def mixedInfo : Frame Board 2 → Option (Core Board 2 × Core Board 2 × InfinitePass.Value)
  | .stopped (.mixed s first) => some
      (first.core, s.core, InfinitePass.repeatAt .zero (PlayNormalization.canonical s) first)
  | _ => none

/-- With the mixed-revisit rule the first four moves continue, and the fifth
returns to the earlier B and settles the inner cycle at neutral Ko. -/
theorem first_mixed_closes :
    (∀ k : Fin 5, live (run game start moves k.val) = true) ∧
    mixedInfo (run game start moves 5) =
      some (Core.initial .B .defense 2, Core.initial .B .defense 2,
        .ko .zero ⟨[], []⟩) := by decide +kernel

/-- All later intentions are absorbed, including the legal placement that
would have closed the outer loop on ply 8 in the raw play. -/
theorem enclosing_return_not_played (k : Nat) (later : 5 ≤ k) :
    run game start moves k = run game start moves 5 := by
  have stopped : ∃ reason, run game start moves 5 = .stopped reason := by
    have hit := first_mixed_closes.2
    cases e : run game start moves 5 with
    | stopped r => exact ⟨r, rfl⟩
    | live _ | illegal => simp [e, mixedInfo] at hit
  obtain ⟨reason, hit⟩ := stopped
  induction later with
  | refl => rfl
  | step _ ih => rw [run, ih, hit]; rfl

/-- On the outer-only path the attacker passes on two successive outside
boards. Both placements inside that segment remain legal on the opposite turn. -/
private def outside (k : Nat) : Move 2 :=
  if k = 0 then .play 1 else if k = 1 ∨ k = 3 then .pass else .play 0

def withoutInner (k : Nat) : Move 2 := if k = 0 then .play 0 else outside (k-1)
def withInner (k : Nat) : Move 2 := if k < 5 then .play 0 else outside (k-5)

private def rawMixed (actions : Nat → Move 2) (k : Nat) :
    Option (Core Board 2 × InfinitePass.Value) := do
  let s ← rawUnder actions k
  let first ← mixedEntry s
  pure (first.core, InfinitePass.repeatAt .zero (PlayNormalization.canonical s) first)

/-- Here the enclosing cycle would score Dead by a pass difference of −2.
Completing the inner cycle first gives an actual Ko; choosing the outer
branch before the first return instead realizes Dead from the same root. -/
theorem enclosing_score_can_differ :
    rawMixed withInner 10 = some (Core.initial .A .attack 2, .dead) ∧
    mixedInfo (run game start withInner 10) =
      some (Core.initial .B .defense 2, Core.initial .B .defense 2, .ko .zero ⟨[],[]⟩) ∧
    mixedInfo (run game start withoutInner 6) =
      some (Core.initial .A .attack 2, Core.initial .A .attack 2, .dead) := by decide +kernel

end Golver.GameModel.NestedCycles
