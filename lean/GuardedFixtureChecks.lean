import GameModelFixtures
import GuardedArena

/-! Public bent-four transition fixture. Compute board-terminal reachability
without assigning a value to any play that continues forever. -/
namespace Golver.GuardedFixtureChecks

open GameModel PlayableMoves

private structure Row (n : Nat) where
  defender : Bool
  ending : Option BoardResult
  edges : List (Action n × Nat)
  deriving Inhabited

/-- The root has index zero. Each discovered funded vertex is expanded once. -/
private def reachable (g : Game (Fin b) n) (c : Core (Fin b) n) (stock : ResourceBudget.Stock) :
    IO (Array (Row n)) := do
  let root : FundedArena.Vertex (Fin b) n 1 := (GoArena.initial g (State.initial c) 0, stock)
  let mut vertices := #[root]
  let mut rows := #[]
  let mut physicalRows : List (GoArena.Node (Fin b) n × List (GuardedArena.Edge (Fin b) n)) := []
  let mut i := 0
  while i < vertices.size do
    let some v := vertices[i]? | throw (IO.userError "missing discovered vertex")
    let mut edges := []
    let candidates ← match physicalRows.lookup v.1.1 with
      | some known => pure known
      | none =>
        let fresh := GuardedArena.row g v.1.1
        physicalRows := (v.1.1, fresh) :: physicalRows
        pure fresh
    for edge in candidates do
      if let some w := GuardedArena.applyEdge (fun _ _ _ _ => 0) v.1.2 v.2 edge then
        let j := vertices.idxOf w
        if j == vertices.size then vertices := vertices.push w
        let action := match edge with | .absorb _ => .pass | .move _ a _ => a
        edges := (action,j) :: edges
    if edges.isEmpty then throw (IO.userError "empty funded row")
    let row : Row n := match v.1.1 with
      | .terminal r => ⟨false, some r, edges.reverse⟩
      | .live core => ⟨core.turn == .defense, none, edges.reverse⟩
    rows := rows.push row
    i := i + 1
  return rows

/-- Least terminal attractor. Round k adds the states whose target side
can force that board terminal within k plies against every reply. -/
private def distances (rows : Array (Row n)) (result : BoardResult) : Array (Option Nat) := Id.run do
  let mut rank : Array (Option Nat) := rows.map fun row => if row.ending == some result then some 0 else none
  for depth in [1:rows.size+1] do
    let old := rank
    for i in [:rows.size] do
      let row := rows[i]!
      if row.ending.isNone && old[i]!.isNone then
        let reached := fun edge : Action n × Nat => old[edge.2]!.isSome
        let canForce := if row.defender == (result == .alive) then row.edges.any reached else row.edges.all reached
        if canForce then rank := rank.set! i (some depth)
    if old == rank then break
  return rank

def checkBentFour : IO Unit :=
  GameModelFixtures.withGameRoots "fixtures/game_model/cases.json" "bent_four_in_the_corner" fun _ _ game roots => do
    unless roots.length == 2 && (roots.map Prod.fst).contains "black_to_move" &&
        (roots.map Prod.fst).contains "white_to_move" do throw (IO.userError "missing bent-four roots")
    for (name, c) in roots do
      let attack := name == "black_to_move"
      unless (c.turn == .attack) == attack && c.board.val == 0 && !(c.koBan.toArray.any id) do
        throw (IO.userError s!"unexpected fixture root {name}")
      for threats in [0,1] do
        let rows ← reachable game c ⟨0,0,threats,0⟩
        let dead := distances rows .dead
        let alive := distances rows .alive
        let expected := if threats == 0 then some (if attack then 15 else 16) else none
        unless dead[0]! == expected && alive[0]!.isNone do
          throw (IO.userError s!"{name}, defender threats {threats}: Dead {repr dead[0]!}, Alive {repr alive[0]!}")
        if threats == 1 then
          let moves := rows[0]!.edges
          let points := moves.filterMap fun e =>
            match e.1 with | .ordinary p => some p.val | _ => none
          unless moves.length == 3 && (moves.countP fun e => e.1 == .pass) == 1 &&
              points.mergeSort == [3, 6] do
            throw (IO.userError s!"unexpected pass or board choices at {name}")
          let some (_, other) := roots.find? (fun pair => pair.1 != name)
            | throw (IO.userError "missing opposite starting turn")
          let passed := FundedArena.step game (fun (_ : Fin 1) _ _ _ => 0)
            ((.live c, 0), ⟨0,0,1,0⟩) .pass
          unless passed == some ((.live other, 0), ⟨0,0,1,0⟩) do
            throw (IO.userError s!"pass did not reach the opposite root at {name}")
          for (a, j) in moves do
            let deathForced := dead[j]!.isSome
            let lifeForced := alive[j]!.isSome
            let expectedPair := if a == .pass then (false,false) else (!attack,attack)
            unless (deathForced,lifeForced) == expectedPair do
              throw (IO.userError s!"{name}, {repr a}: Dead {deathForced}, Alive {lifeForced}")
        IO.println s!"bent-four {name}: {threats} defending threats, board Dead {repr dead[0]!}, board Alive {repr alive[0]!}, {rows.size} reachable vertices"

#eval checkBentFour

end Golver.GuardedFixtureChecks
