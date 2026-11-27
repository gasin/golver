import GuardedArena
import TraceFunding

/-! For a prescribed physical line, expose one stock-independent target and
a funding condition valid at all finite endowments. Keep the ordered actions
so the resource summary never imposes an equality on ko scores. -/
namespace Golver.GameModel.GuardedTrace

open GoArena (Node)
open ResourceBudget (Stock)
variable {B : Type} {n k : Nat} [DecidableEq B]

structure Line (B : Type) (n : Nat) where
  target : Node B n
  actions : TraceFunding.Trace n
  deriving DecidableEq, Repr

/-- Inspect physical moves in chronological order. A board ending absorbs
any later intentions without charging even a pass. -/
def inspect (g : Game B n) (node : Node B n) : List (Move n) → Option (Line B n)
  | [] => some ⟨node, []⟩
  | m :: ms => do
    match ← GuardedArena.physical g node m with
    | .absorb r => return ⟨.terminal r, []⟩
    | .move c a dest =>
      let tail ← inspect g dest ms
      return {tail with actions := (c.turn,a) :: tail.actions}

/-- Independent operational reference: apply each original funded move,
including the last placement if it reaches a board ending. -/
def replay (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) : List (Move n) → Option (FundedArena.Vertex B n k)
  | [] => some v
  | m :: ms => (FundedArena.step g update v m).bind fun w => replay g update w ms

private theorem replay_terminal (g : Game B n) (update : FundedArena.Monitor B n k)
    (r : BoardResult) (mem : Fin k) (b : Stock) (ms : List (Move n)) :
    replay g update ((.terminal r,mem),b) ms = some ((.terminal r,mem),b) := by
  induction ms with
  | nil => rfl
  | cons m ms ih => simpa [replay,FundedArena.step] using ih

private theorem replay_charges (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) (ms : List (Move n)) :
    (replay g update v ms).map (fun w => (w.1.1,w.2)) =
    (inspect g v.1.1 ms).bind (fun line =>
      (TraceFunding.run v.2 line.actions).map (line.target, ·)) := by
  induction ms generalizing v with
  | nil => rfl
  | cons m ms ih =>
    rw [replay, ← GuardedArena.step_eq, inspect]
    cases edge : GuardedArena.physical g v.1.1 m with
    | none => simp
    | some e =>
      cases e with
      | absorb r => simp [GuardedArena.applyEdge, replay_terminal, TraceFunding.run]
      | move c a dest =>
        simp only [Option.bind_some,GuardedArena.applyEdge]
        cases pay : v.2.charge c.turn a with
        | none =>
          cases tail : inspect g dest ms <;> simp [tail,TraceFunding.run,pay]
        | some after =>
          simp only [Option.map_some,Option.bind_some,ih]
          cases tail : inspect g dest ms <;> simp [tail,TraceFunding.run,pay]

/-- For any finite endowment, instantiate the same inspected line with a
single stock test. This projects out observation memory only; the evaluator
can still read the chronological action sequence. -/
theorem replay_eq (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) (ms : List (Move n)) :
    (replay g update v ms).map (fun w => (w.1.1,w.2)) =
    (inspect g v.1.1 ms).bind (fun line =>
      (TraceFunding.settle v.2 (TraceFunding.summarize line.actions)).map (line.target, ·)) := by
  simpa only [TraceFunding.run_eq_settle] using replay_charges g update v ms

/-- An accepted physical line is playable iff each side can cover all its
mandatory recaptures, irrespective of available pass credits. -/
theorem affordable_iff (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) (ms : List (Move n)) (line : Line B n)
    (checked : inspect g v.1.1 ms = some line) :
    (replay g update v ms).isSome = true ↔
      (TraceFunding.summarize line.actions).defenseThreat ≤ v.2.defenseThreat ∧
      (TraceFunding.summarize line.actions).attackThreat ≤ v.2.attackThreat := by
  have h := congrArg Option.isSome (replay_charges g update v ms)
  simp only [checked,Option.bind_some,Option.isSome_map] at h
  rw [h,TraceFunding.funded_iff]

private theorem inspect_terminal (g : Game B n) (r : BoardResult) (ms : List (Move n)) :
    inspect g (.terminal r) ms = some ⟨.terminal r, []⟩ := by
  cases ms <;> rfl

/-- The second segment is inspected at the first segment's physical target,
including its updated turn and ko ban. -/
theorem inspect_append (g : Game B n) (node : Node B n) (u v : List (Move n)) :
    inspect g node (u ++ v) =
      (do let first ← inspect g node u
          let second ← inspect g first.target v
          return {second with actions := first.actions ++ second.actions}) := by
  induction u generalizing node with
  | nil => cases h : inspect g node v <;> simp [inspect,h]
  | cons m ms ih =>
    rw [List.cons_append, inspect, inspect]
    cases edge : GuardedArena.physical g node m with
    | none => rfl
    | some e =>
      cases e with
      | absorb r => simp [inspect_terminal]
      | move c a dest =>
        simp only [ih]
        cases hx : inspect g dest ms with
        | none => simp [hx]
        | some tail => cases hy : inspect g tail.target v <;> simp [hx,hy]

/-- A closed physical lap funds k repetitions iff each side can cover k
times its mandatory threat demand. This covers a chosen line with its true
ko bans; either player may choose another legal exit during search. -/
theorem lap_affordable (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) (lap : List (Move n)) (actions : TraceFunding.Trace n)
    (closed : inspect g v.1.1 lap = some ⟨v.1.1,actions⟩) (count : Nat) :
    (replay g update v ((List.replicate count lap).flatten)).isSome = true ↔
      count * (TraceFunding.summarize actions).defenseThreat ≤ v.2.defenseThreat ∧
      count * (TraceFunding.summarize actions).attackThreat ≤ v.2.attackThreat := by
  have seen (t : Nat) : inspect g v.1.1 ((List.replicate t lap).flatten) =
      some ⟨v.1.1,TraceFunding.repeats actions t⟩ := by
    induction t with
    | zero => rfl
    | succ t ih =>
      rw [List.replicate_succ, List.flatten_cons, inspect_append, closed]
      simp [ih,TraceFunding.repeats]
  simpa only [TraceFunding.summarize_repeats,TraceFunding.scale] using
    affordable_iff g update v _ _ (seen count)

end Golver.GameModel.GuardedTrace
