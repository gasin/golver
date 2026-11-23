import GameModel
import Lean

open Golver.GameModel Lean

namespace Golver.GameModelFixtures

local instance : FromJson Side where
  fromJson? json := do
    match ← json.getStr? with
    | "attack" => return .attack
    | "defense" => return .defense
    | side => throw s!"unknown side: {side}"

local instance : FromJson BoardResult where
  fromJson? json := do
    match ← json.getStr? with
    | "alive" => return .alive
    | "dead" => return .dead
    | result => throw s!"unknown board result: {result}"

local instance : FromJson Resources where
  fromJson? json := do
    return ⟨← json.getObjValAs? Int "passes", ← json.getObjValAs? Int "koThreats"⟩

private structure Expected where
  status : String
  entryResources : Resources
  passes : List Side
  koThreats : List Side
  deriving FromJson, DecidableEq, Repr

private def Expected.ofValue : Value → Expected
  | .dead => ⟨"dead", Resources.zero, [], []⟩
  | .alive => ⟨"alive", Resources.zero, [], []⟩
  | .ko resources tie => ⟨"ko", resources, tie.passes, tie.koThreats⟩

private structure Check where
  path : List (Option Nat)
  expected : Expected
  deriving FromJson

private structure Root where
  name : String
  board : Nat
  side : Side
  koBans : List Nat
  initialResources : Resources
  checks : List Check
  deriving FromJson

private structure Placement where
  board : Nat
  side : Side
  point : Nat
  next : Nat
  deriving FromJson

private structure Terminal where
  board : Nat
  result : BoardResult
  deriving FromJson

private structure Fixture where
  name : String
  boardCount : Nat
  pointCount : Nat
  placements : List Placement
  terminals : List Terminal
  roots : List Root
  deriving FromJson

private def require (result : Except String α) (context : String) : IO α :=
  match result with
  | .ok value => pure value
  | .error error => throw (IO.userError s!"{context}: {error}")

private def index (name : String) (value count : Nat) : Except String (Fin count) :=
  if inside : value < count then .ok ⟨value, inside⟩
  else .error s!"{name} index {value} is out of range {count}"

private def key (board : Nat) (side : Side) (point count : Nat) : Nat :=
  (board * 2 + (if side = .attack then 0 else 1)) * count + point

private def Fixture.toGame (fixture : Fixture) :
    Except String (Game (Fin fixture.boardCount) fixture.pointCount) := do
  let entries ← fixture.placements.mapM fun row => do
    let _ ← index "board" row.board fixture.boardCount
    let _ ← index "point" row.point fixture.pointCount
    let next ← index "next board" row.next fixture.boardCount
    return (key row.board row.side row.point fixture.pointCount, next)
  let outcomes ← fixture.terminals.mapM fun row => do
    let _ ← index "terminal board" row.board fixture.boardCount
    return (row.board, row.result)
  let placements := Std.HashMap.ofList entries
  let terminal := Std.HashMap.ofList outcomes
  unless placements.size == entries.length && terminal.size == outcomes.length do
    throw "duplicate placement or terminal"
  return {
    boards := List.finRange fixture.boardCount
    covers := by intro board; simp
    terminal := fun board => terminal[board.val]?
    place := fun board side point => placements[key board.val side point.val fixture.pointCount]?
  }

private def evaluatePath (game : Game (Fin boards) points) (e : Resources) :
    State (Fin boards) points → List (Option Nat) → Except String Value
  | state, [] =>
    match game.valueWithin e game.observationBound state with
    | some value => .ok value
    | none => .error "a reachable state has no value"
  | state, point :: rest => do
    let move ← match point with
      | none => pure Move.pass
      | some p => Move.play <$> index "path point" p points
    match game.advance state move with
    | none => throw s!"move {repr move} is unavailable"
    | some (.done result) =>
      if rest.isEmpty then return result.toValue
      else throw "path continues after a terminal board"
    | some (.next next) => evaluatePath game e next rest

private def runRoot (game : Game (Fin boards) points) (root : Root) : IO Unit := do
  let core ← require (do
    let board ← index "root board" root.board boards
    let bans ← root.koBans.mapM fun p => index "ko ban" p points
    return (⟨board, root.side, Vector.ofFn fun p => bans.contains p⟩ : Core (Fin boards) points)
    : Except String (Core (Fin boards) points)) root.name
  let paths := root.checks.map Check.path
  unless paths.contains [] do
    throw (IO.userError s!"{root.name}: missing the root check")
  if (game.terminal core.board).isNone then
    for move in game.legalMoves core do
      let path := match move with
        | .pass => [none]
        | .play point => [some point.val]
      unless paths.contains path do
        throw (IO.userError s!"{root.name}: missing a first-move check for {repr move}")
  for check in root.checks do
    let value := if check.path.isEmpty then
      match game.solve root.initialResources core with
      | some result => .ok result
      | none => .error "the root has no value"
    else
      evaluatePath game root.initialResources (State.initial core) check.path
    let result ← require value s!"{root.name} {repr check.path}"
    let actual := Expected.ofValue result
    unless actual = check.expected do
      throw (IO.userError s!"{root.name} {repr check.path}: expected {repr check.expected}, got {repr actual}")

private def runFixture (fixture : Fixture) : IO Unit := do
  let game ← require fixture.toGame fixture.name
  for root in fixture.roots do
    runRoot game root
  let checks := (fixture.roots.map (·.checks.length)).sum
  IO.println s!"{fixture.name}: {checks} checks"

def run (path : String) : IO Unit := do
  let input ← IO.FS.readFile path
  let fixtures ← require ((Json.parse input).bind fromJson? : Except String (List Fixture)) path
  for fixture in fixtures do
    runFixture fixture

end Golver.GameModelFixtures

def main : IO Unit := Golver.GameModelFixtures.run "fixtures/game_model/cases.json"
