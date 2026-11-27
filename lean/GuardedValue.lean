import GuardedArena
import FundedValue

/-! Instantiate one stock-independent table of physical moves for concrete
initial stocks. The resulting games have the same owners, ordered successor
lists, and minimax grades as the funded reference solver. -/
namespace Golver.GameModel.GuardedValue

open Golver ResourceBudget
variable {B : Type} {n k z : Nat} [DecidableEq B] {g : Game B n}

/-- A physical table shared across all observation memories and stocks.
Its proof of correctness is erased during computation. -/
structure Prepared (g : Game B n) where
  table : GuardedArena.Table B n
  exactRows : ∀ {k : Nat} (update : FundedArena.Monitor B n k) (v : FundedArena.Vertex B n k),
    GuardedArena.successors table update v = FundedArena.successors g update v

def prepare (g : Game B n) : Prepared g :=
  ⟨GuardedArena.build g, GuardedArena.successors_eq g⟩

omit [DecidableEq B] in
private theorem encoded_within {stock : Stock} (i : Fin (FundedArena.vertices g k stock).length) :
    (FundedArena.decode g k stock i).2.Within stock := by
  have mem : FundedArena.decode g k stock i ∈ FundedArena.vertices g k stock :=
    List.getElem_mem ..
  obtain ⟨node, _, hit⟩ := List.mem_flatMap.mp mem
  obtain ⟨balance, allowed, eq⟩ := List.mem_map.mp hit
  rw [← eq]
  exact (Stock.mem_states ..).1 allowed

private theorem successor_within (t : Prepared g) (stock : Stock) (update : FundedArena.Monitor B n k)
    (i : Fin (FundedArena.vertices g k stock).length) (w : FundedArena.Vertex B n k)
    (h : w ∈ GuardedArena.successors t.table update (FundedArena.decode g k stock i)) :
    w.2.Within stock := by
  rw [t.exactRows] at h
  obtain ⟨j, _, seen⟩ := (FundedArena.moves_exactly g stock update i w).2 ((FundedArena.edge_iff ..).1 h)
  rw [← seen]
  exact encoded_within j

private def encodeList (g : Game B n) (stock : Stock) (xs : List (FundedArena.Vertex B n k))
    (within : ∀ w ∈ xs, w.2.Within stock) : List (Fin (FundedArena.vertices g k stock).length) :=
  xs.attach.map fun w => FundedArena.encode g stock w.val (within w.val w.property)

private theorem encodeList_congr (stock : Stock) {xs ys : List (FundedArena.Vertex B n k)}
    (hx : ∀ w ∈ xs, w.2.Within stock) (hy : ∀ w ∈ ys, w.2.Within stock) (eq : xs = ys) :
    encodeList g stock xs hx = encodeList g stock ys hy := by
  subst ys
  rfl

private def next (t : Prepared g) (stock : Stock) (update : FundedArena.Monitor B n k)
    (i : Fin (FundedArena.vertices g k stock).length) :=
  encodeList g stock (GuardedArena.successors t.table update (FundedArena.decode g k stock i))
    (successor_within t stock update i)

private theorem next_eq (t : Prepared g) (stock : Stock) (update : FundedArena.Monitor B n k)
    (i : Fin (FundedArena.vertices g k stock).length) :
    next t stock update i = (FundedArena.compile g stock update).next i :=
  encodeList_congr stock (successor_within t stock update i)
    (fun w hw => successor_within t stock update i w (by rwa [t.exactRows]))
    (t.exactRows update _)

/-- Instantiate the resource and monitor components while reading physical
destinations from the prepared table. The table does not depend on either. -/
def instantiate (t : Prepared g) (stock : Stock) (update : FundedArena.Monitor B n k) :
    OmegaGame.Arena (FundedArena.vertices g k stock).length where
  defender i := match (FundedArena.decode g k stock i).1.1 with
    | .terminal _ => false
    | .live c => decide (c.turn = .defense)
  next := next t stock update
  live i := by rw [next_eq]; exact (FundedArena.compile g stock update).live i

private theorem arena_eq {left right : OmegaGame.Arena n} (owners : left.defender = right.defender)
    (edges : left.next = right.next) : left = right := by
  cases left
  cases right
  simp_all

/-- Exact arena equality also preserves edges to terminals and the legal
continuations of arbitrary, including nonperiodic, histories. -/
theorem instantiate_eq (t : Prepared g) (stock : Stock) (update : FundedArena.Monitor B n k) :
    instantiate t stock update = FundedArena.compile g stock update :=
  arena_eq rfl (funext (next_eq t stock update))

/-- Supply a stock when querying the table. This reference evaluation still
enumerates the funded states for that particular query. -/
def solve (t : Prepared g) (update : FundedArena.Monitor B n k) (classify : FundedValue.Grades B n k z)
    (s : State B n) (mem : Fin k) (stock : Stock) : Fin (z+2) :=
  OmegaRank.solve (instantiate t stock update) (FundedValue.label classify ∘ FundedArena.decode g k stock)
    (FundedArena.start g stock s mem)

theorem solve_eq (t : Prepared g) (update : FundedArena.Monitor B n k)
    (classify : FundedValue.Grades B n k z) (s : State B n) (mem : Fin k) (stock : Stock) :
    solve t update classify s mem stock = FundedValue.solve g update classify s mem stock := by
  simp only [solve, instantiate_eq, FundedValue.solve]

/-- Every initial balance is admitted by the same prepared object. The
unique profile still permits memory and grades to grow with the stock. -/
theorem profile_iff (t : Prepared g) (s : State B n) (memorySize gradeCount : Stock → Nat)
    (update : (b : Stock) → FundedArena.Monitor B n (memorySize b))
    (classify : (b : Stock) → FundedValue.Grades B n (memorySize b) (gradeCount b))
    (mem : (b : Stock) → Fin (memorySize b)) (profile : (b : Stock) → Fin (gradeCount b+2)) :
    (∀ b, FundedValue.IsValue g (update b) (classify b) s (mem b) b (profile b)) ↔
      profile = fun b => solve t (update b) (classify b) s (mem b) b := by
  simp only [solve_eq]
  exact FundedValue.profile_iff ..

end Golver.GameModel.GuardedValue
