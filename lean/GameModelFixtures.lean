import InfinitePass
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

local instance : FromJson InfinitePass.PassConsumption where
  fromJson? json := do
    if let .ok side := fromJson? (α := Side) json then
      return .once side
    match ← json.getObjValAs? (List Side) "repeat" with
    | [first, second] =>
      if first.opponent = second then return .infinite first
      else throw "pass period must alternate sides"
    | _ => throw "pass period must have two sides"

private structure InfiniteExpected where
  status : String
  entryResources : Resources
  passes : List InfinitePass.PassConsumption
  koThreats : List Side
  deriving FromJson, DecidableEq, Repr

private def InfiniteExpected.ofValue : InfinitePass.Value → InfiniteExpected
  | .dead => ⟨"dead", Resources.zero, [], []⟩
  | .alive => ⟨"alive", Resources.zero, [], []⟩
  | .ko resources tie => ⟨"ko", resources, tie.passes, tie.koThreats⟩

private structure Check where
  path : List (Option Nat)
  expected : Option Expected := none
  infiniteExpected : Option InfiniteExpected := none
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
  slowLeanInfinite : Option Bool := none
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

private def evaluateInfinitePath (game : Game (Fin boards) points) (e : Resources) :
    InfinitePass.State (Fin boards) points → List (Option Nat) → Except String InfinitePass.Value
  | state, [] =>
    match InfinitePass.valueWithin game e (InfinitePass.observationBound game) state with
    | some value => .ok value
    | none => .error "the infinite-pass continuation has no value"
  | state, point :: rest => do
    let move ← match point with
      | none => pure Move.pass
      | some p => Move.play <$> index "path point" p points
    match InfinitePass.advance game state move with
    | none => .error "the infinite-pass path cannot continue"
    | some (.done result) =>
      if rest.isEmpty then return InfinitePass.Value.ofBoardResult result
      else throw "path continues after a terminal board"
    | some (.next next) => evaluateInfinitePath game e next rest

private def Root.toCore (root : Root) (boards points : Nat) : Except String (Core (Fin boards) points) := do
  let board ← index "root board" root.board boards
  let bans ← root.koBans.mapM fun p => index "ko ban" p points
  return ⟨board, root.side, Vector.ofFn fun p => bans.contains p⟩

private def runRoot (game : Game (Fin boards) points) (root : Root) (runInfinite : Bool) : IO Unit := do
  let core ← require (root.toCore boards points) root.name
  let requireOpenings (rule : String) (checks : List Check) : IO Unit := do
    if checks.isEmpty then return
    let paths := checks.map Check.path
    unless paths.contains [] do
      throw (IO.userError s!"{root.name} / {rule}: missing the root check")
    if (game.terminal core.board).isNone then
      for move in game.legalMoves core do
        let path := match move with
          | .pass => [none]
          | .play point => [some point.val]
        unless paths.contains path do
          throw (IO.userError s!"{root.name} / {rule}: missing a first-move check for {repr move}")
  unless !root.checks.isEmpty &&
      root.checks.all (fun c => c.expected.isSome || c.infiniteExpected.isSome) do
    throw (IO.userError s!"{root.name}: each check needs at least one rule expectation")
  requireOpenings "FirstRevisit" (root.checks.filter (·.expected.isSome))
  requireOpenings "Infinite" (root.checks.filter (·.infiniteExpected.isSome))
  for check in root.checks do
    if let some expected := check.expected then
      let value := if check.path.isEmpty then
        match game.solve root.initialResources core with
        | some v => .ok v
        | none => .error "the root has no value"
      else
        evaluatePath game root.initialResources (State.initial core) check.path
      let result ← require value s!"{root.name} FirstRevisit {repr check.path}"
      let actual := Expected.ofValue result
      unless actual = expected do
        throw (IO.userError s!"{root.name} FirstRevisit {repr check.path}: expected {repr expected}, got {repr actual}")
    if !runInfinite then continue
    if let some expected := check.infiniteExpected then
      let result := if check.path.isEmpty then
        match InfinitePass.solve game root.initialResources core with
        | some v => .ok v
        | none => .error "the infinite-pass root has no value"
      else
        evaluateInfinitePath game root.initialResources (InfinitePass.State.initial core) check.path
      let value ← require result s!"{root.name} infinite {repr check.path}"
      let actual := InfiniteExpected.ofValue value
      unless actual = expected do
        throw (IO.userError s!"{root.name} infinite {repr check.path}: expected {repr expected}, got {repr actual}")

private def runFixture (fixture : Fixture) (includeSlow : Bool) : IO Unit := do
  let game ← require fixture.toGame fixture.name
  let runInfinite := includeSlow || !(fixture.slowLeanInfinite.getD false)
  for root in fixture.roots do
    runRoot game root runInfinite
  let checks := fixture.roots.flatMap Root.checks
  let standard := checks.countP (·.infiniteExpected.isSome)
  let reference := checks.countP (·.expected.isSome)
  let standardReport := if runInfinite then toString standard else s!"0 ({standard} with --slow)"
  IO.println s!"{fixture.name}: {checks.length} paths, Infinite {standardReport}, FirstRevisit {reference}"

private def readFixtures (path : String) : IO (List Fixture) := do
  let input ← IO.FS.readFile path
  require ((Json.parse input).bind fromJson?) path

/-- Give a model check the same public fixture, core and ban conversion as
the existing path regressions. -/
def withGameRoots (path name : String)
    (check : (b n : Nat) → Game (Fin b) n → List (String × Core (Fin b) n) → IO Unit) : IO Unit := do
  let fixtures ← readFixtures path
  let some f := fixtures.find? (fun f => f.name == name)
    | throw (IO.userError s!"missing fixture {name}")
  let game ← require f.toGame name
  let roots ← f.roots.mapM fun r => do
    let core ← require (r.toCore f.boardCount f.pointCount) r.name
    return (r.name, core)
  check f.boardCount f.pointCount game roots

def run (path : String) (includeSlow : Bool) : IO Unit := do
  let fixtures ← readFixtures path
  for fixture in fixtures do
    runFixture fixture includeSlow

end Golver.GameModelFixtures

def main (args : List String) : IO Unit := do
  let includeSlow ← match args with
    | [] => pure false
    | ["--slow"] => pure true
    | _ => throw (IO.userError "usage: GameModelFixtures [--slow]")
  Golver.GameModelFixtures.run "fixtures/game_model/cases.json" includeSlow
