import OrderedPlay

namespace Golver.GameModel.OrderedPlayExamples

open PhysicalPlay OrderedPlay

/-- A finite synthetic board. Points 0 and 1 reach opposite board terminals.
Point 2 alternates between two open boards and can be retaken by either side. -/
inductive Board where
  | root | other | captured | safe
  deriving DecidableEq, Repr

def game : Game Board 3 where
  boards := [.root, .other, .captured, .safe]
  covers := by intro b; cases b <;> simp
  terminal b := match b with
    | .captured => some .dead
    | .safe => some .alive
    | _ => none
  place b _ p := match p.val, b with
    | 0, .root | 0, .other => some .captured
    | 1, .root | 1, .other => some .safe
    | 2, .root => some .other
    | 2, .other => some .root
    | _, _ => none

def start : State Board 3 := State.initial (Core.initial .root .attack 3)

private def route (point : Fin 3) (plies : Nat) :=
  PlayableMoves.passAfter (fun _ => .play point) plies

private def accepted : Frame Board 3 → Bool
  | .illegal => false
  | _ => true

private theorem legal_route (p : Fin 3) (plies : Nat)
    (checked : ∀ i : Fin (plies+1),
      accepted (run game start (fun _ => .play p) i.val) = true) :
    Legal game start (route p plies) := by
  apply PlayableMoves.extend_prefix
  intro i hi illegal
  have ok := checked ⟨i, by omega⟩
  simp [illegal, accepted] at ok

/-- Observe the physical finite event, including the real accounting on a
mixed repeat. This has no value on either a live frame or an illegal frame. -/
private def finiteValue : Frame Board 3 → Option InfinitePass.Value
  | .stopped (.board b) => some (OutcomeScore.embed (.ofBoardResult b))
  | .stopped (.mixed s earlier) => some (OutcomeScore.embed
      (InfinitePass.repeatAt .zero (PlayNormalization.canonical s) earlier))
  | _ => none

private theorem score_at (judge : Adjudication Board 3) (m : Nat → Move 3) (k : Nat)
    (v : InfinitePass.Value) (checked : finiteValue (run game start m k) = some v) :
    HasScore game .zero judge start m v.score := by
  cases h : run game start m k with
  | live _ | illegal => simp [h, finiteValue] at checked
  | stopped reason =>
    refine ⟨reason.ending, .finite h, ?_⟩
    cases reason <;> simp [h, finiteValue] at checked <;> subst v <;> rfl

/-- Only the first move on the cycle is free. The defender and then the
attacker pay one threat apiece. The first repeated core has zero resource
balance, and no passes precede the repetition. -/
def cycleKo : InfinitePass.Value := .ko .zero ⟨[], [.defense, .attack]⟩

theorem three_attainable (judge : Adjudication Board 3) :
    (Legal game start (route 0 1) ∧
      HasScore game .zero judge start (route 0 1) InfinitePass.Value.dead.score) ∧
    (Legal game start (route 2 3) ∧
      HasScore game .zero judge start (route 2 3) cycleKo.score) ∧
    (Legal game start (route 1 1) ∧
      HasScore game .zero judge start (route 1 1) InfinitePass.Value.alive.score) := by
  exact ⟨⟨legal_route 0 1 (by decide +kernel),
            score_at judge _ 1 .dead (by decide +kernel)⟩,
         ⟨legal_route 2 3 (by decide +kernel),
            score_at judge _ 3 _ (by decide +kernel)⟩,
         ⟨legal_route 1 1 (by decide +kernel),
            score_at judge _ 1 .alive (by decide +kernel)⟩⟩

private theorem changes (b : Board) : WaitBoard.PlacingChanges game b := by
  intro _ i
  obtain ⟨v, h⟩ := i
  obtain rfl | rfl | rfl : v = 0 ∨ v = 1 ∨ v = 2 := by omega
  all_goals cases b <;> simp [game]

private theorem pass_history (k : Nat) : ∀ e ∈ (WaitBoard.followPasses start k).history,
    e.move = .pass := by
  induction k with
  | zero => simp [WaitBoard.followPasses, start, State.initial]
  | succ k ih =>
    intro e he
    simp only [WaitBoard.followPasses, WaitBoard.passed, List.mem_append, List.mem_singleton] at he
    obtain earlier | rfl := he
    · exact ih _ earlier
    · rfl

private theorem pass_stream (k : Nat) :
    run game start (fun _ => .pass) k = .live (WaitBoard.followPasses start k) := by
  induction k with
  | zero => rfl
  | succ k ih =>
    rw [run, ih, step, WaitBoard.follow_transition (s := start) (g := game) rfl (changes .root)]
    let t := WaitBoard.followPasses start (k+1)
    have same : t.core.board = Board.root := by simp [t, start, State.initial, Core.initial]
    have openBoard : game.terminal t.core.board = none := same ▸ (by rfl)
    have openHistory : WaitCoreBound.OpenHistory t :=
      fun i _ e he => pass_history (k+1) e (List.mem_of_mem_drop he)
    exact (show inspect game t = .live t from by
      simp [inspect, openBoard, (mixedEntry_none_iff _).2 openHistory])

/-- From the same live root one may also pass forever. The physical runner
distinguishes that ending from both a board terminal and a mixed repetition. -/
theorem wait_forever (judge : Adjudication Board 3) :
    let anchor := PlayNormalization.permanent (WaitBoard.followPasses start 2)
    Legal game start (fun _ => .pass) ∧
      HasScore game .zero judge start (fun _ => .pass) (judge anchor).score := by
  refine ⟨PlayableMoves.always_pass_legal game start, .permanent _, .permanent (j := 0) ?_ (by simp) (pass_stream 2), rfl⟩
  intro k _
  refine ⟨rfl, _, pass_stream k, ?_⟩
  cases k <;> rfl

/-- This concrete fallback is a witness, not a global scoring convention:
both players here can reach a favorable board terminal directly, so the
bilateral-Ko trigger leaves the supplied Alive adjudication in force. -/
theorem pass_with_alive_fallback :
    HasScore game .zero (WaitCompile.bilateralAt game changes .zero (fun _ => .alive))
      start (fun _ => .pass) InfinitePass.Value.alive.score := by
  let judge := WaitCompile.bilateralAt game changes .zero (fun _ => .alive)
  have checked : judge (PlayNormalization.permanent (WaitBoard.followPasses start 2)) = .alive := by
    decide +kernel
  simpa only [checked] using (wait_forever judge).2

namespace CenterWait

/-- On the center board each side can initiate a different ko. The matching
end board allows the other side to retake. -/
inductive Board where
  | left | right | center
  deriving DecidableEq, Repr

def game : Game Board 1 where
  boards := [.left, .right, .center]
  covers := by intro b; cases b <;> simp
  terminal _ := none
  place b turn _ := match b, turn with
    | .left, .attack | .right, .defense => some .center
    | .center, .attack => some .right
    | .center, .defense => some .left
    | _, _ => none

private theorem changes (b : Board) : WaitBoard.PlacingChanges game b := by
  intro t p
  cases b <;> cases t <;> simp [game]

private def initial := State.initial (Core.initial Board.left .attack 1)
private def moves : Nat → Move 1
  | 0 => .play 0
  | _+1 => .pass

/-- The first defender pass clears a ko ban. At the clean pair thereafter,
the attacker-phase pass balance is +1, and the defender-phase balance is 0. -/
def result : InfinitePass.Value := .ko ⟨1,0⟩ ⟨[.once .defense, .infinite .attack], []⟩

private def adjudicate : Frame Board 1 → Option InfinitePass.Value
  | .live s => some (WaitCompile.bilateralAt game changes .zero (fun _ => .dead)
      (PlayNormalization.permanent s))
  | _ => none

/-- Concrete physical prefix at the first clean repeat. Since the alternative
adjudication returns Dead, this Ko certifies that both exits were scored Ko.
The doubled pass coordinate 1 witnesses a payoff of +½. -/
theorem bilateral_mean_on_physical_prefix :
    adjudicate (run game initial moves 4) = some result := by decide +kernel

end CenterWait

end Golver.GameModel.OrderedPlayExamples
