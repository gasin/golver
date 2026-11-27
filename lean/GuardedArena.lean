import FundedArena

/-! Materialize the physical move graph once. Each outgoing live edge stores
the tagged move and its physical destination. The same row can be replayed
with any finite stock and any resource-sensitive observation memory. -/
namespace Golver.GameModel.GuardedArena

open GoArena (Node)
open ResourceBudget (Stock)

inductive Edge (B : Type) (n : Nat) where
  | absorb (result : BoardResult)
  | move (source : Core B n) (action : PlayableMoves.Action n) (target : Node B n)
  deriving DecidableEq, Repr

variable {B : Type} {n k : Nat}

/-- Compile a physical move without consulting either player's stock. -/
def physical [DecidableEq B] (g : Game B n) (node : Node B n) (m : Move n) : Option (Edge B n) :=
  match node with
  | .terminal r => some (.absorb r)
  | .live c => (g.advanceContinuing (State.initial c) m).map fun dest =>
      .move c (PlayableMoves.tag c m) (GoArena.observe dest)

/-- Applying a stored edge uses its source for both funding and observation.
A move into a board terminal still pays; the absorbing self-loop does not. -/
def applyEdge (update : FundedArena.Monitor B n k) (mem : Fin k) (b : Stock) :
    Edge B n → Option (FundedArena.Vertex B n k)
  | .absorb r => some ((.terminal r, mem), b)
  | .move c a dest => (b.charge c.turn a).map fun after => ((dest, update mem b c a), after)

theorem step_eq [DecidableEq B] (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) (m : Move n) :
    (physical g v.1.1 m).bind (applyEdge update v.1.2 v.2) = FundedArena.step g update v m := by
  rcases v with ⟨⟨node, mem⟩, b⟩
  cases node with
  | terminal r => rfl
  | live c =>
    cases advance : g.advanceContinuing (State.initial c) m <;>
      cases pay : b.charge c.turn (PlayableMoves.tag c m) <;>
      simp [physical, applyEdge, FundedArena.step, GoArena.step, advance, pay]

/-- The table has one row per physical node, shared by all budgets and monitors. -/
structure Table (B : Type) (n : Nat) where
  rows : List (Node B n × List (Edge B n))

/-- A single physical row can also be generated or cached on demand. -/
def row [DecidableEq B] (g : Game B n) : Node B n → List (Edge B n)
  | .terminal r => [.absorb r]
  | .live c =>
    (.pass :: (List.finRange n).map Move.play).filterMap (physical g (.live c))

/-- Testing the physical move already checks placement legality. Building
a row can therefore run the board transition once per candidate. -/
private theorem live_row [DecidableEq B] (g : Game B n) (c : Core B n) :
    row g (.live c) = (g.legalMoves c).filterMap (physical g (.live c)) := by
  simp only [row, Game.legalMoves, List.filterMap_cons, List.filterMap_filter]
  have same (m : Move n) : (if (g.boardAfter c m).isSome then physical g (.live c) m else none) =
      physical g (.live c) m := by
    cases h : g.boardAfter c m with
    | some b => rfl
    | none => simp [h, physical, Game.advanceContinuing, State.initial]
  simp only [same]

def build [DecidableEq B] (g : Game B n) : Table B n :=
  let nodes := ((GoArena.vertices g 1).map Prod.fst).eraseDups
  ⟨nodes.map fun node => (node, row g node)⟩

private theorem lookup_rows {α β : Type} [DecidableEq α] (f : α → β)
    (xs : List α) (x : α) (h : x ∈ xs) :
    (xs.map fun y => (y, f y)).lookup x = some (f x) := by
  induction xs with
  | nil => simp at h
  | cons y ys ih =>
    by_cases same : x = y
    · subst y
      simp
    · simp only [List.mem_cons] at h
      have neq : (x == y) = false := beq_eq_false_iff_ne.mpr same
      simpa [List.lookup_cons, neq] using ih (h.resolve_left same)

theorem lookup_build [DecidableEq B] (g : Game B n) (v : Node B n) :
    (build g).rows.lookup v = some (row g v) := by
  apply lookup_rows
  apply List.mem_eraseDups.mpr
  exact List.mem_map.mpr ⟨(v, 0), GoArena.covers g (k := 1) (v, 0), rfl⟩

/-- The hot path uses only the table, the incoming memory and the remaining
stocks. Physical legality and the destination were determined at build time. -/
def successors [DecidableEq B] (table : Table B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) : List (FundedArena.Vertex B n k) :=
  ((table.rows.lookup v.1.1).getD []).filterMap (applyEdge update v.1.2 v.2)

/-- A lazily generated row preserves each funded successor, its multiplicity
and its position in the move order. -/
theorem row_successors_eq [DecidableEq B] (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) :
    (row g v.1.1).filterMap (applyEdge update v.1.2 v.2) = FundedArena.successors g update v := by
  rcases v with ⟨⟨node, mem⟩, b⟩
  cases node with
  | terminal r => rfl
  | live c =>
    simp only [live_row, List.filterMap_filterMap, FundedArena.successors]
    exact congrArg (fun f => (g.legalMoves c).filterMap f)
      (funext fun m => step_eq g update ((.live c,mem),b) m)

theorem successors_eq [DecidableEq B] (g : Game B n) (update : FundedArena.Monitor B n k)
    (v : FundedArena.Vertex B n k) :
    successors (build g) update v = FundedArena.successors g update v := by
  simpa only [successors,lookup_build,Option.getD_some] using row_successors_eq g update v

end Golver.GameModel.GuardedArena
