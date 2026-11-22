import Std

namespace Golver.GameModel

inductive Side where
  | attack
  | defense
  deriving DecidableEq, Repr

def Side.opponent : Side → Side
  | .attack => .defense
  | .defense => .attack

inductive Move (pointCount : Nat) where
  | pass
  | play (point : Fin pointCount)
  deriving DecidableEq, Repr

inductive BoardResult where
  | alive
  | dead
  deriving DecidableEq, Repr

/-- A finite board domain and its rules, before accounting for the ko ban. -/
structure Game (Board : Type) (pointCount : Nat) where
  boards : List Board
  covers : ∀ board, board ∈ boards
  terminal : Board → Option BoardResult
  place : Board → Side → Fin pointCount → Option Board

/-- One Boolean per point gives a canonical representation of a set of ko bans. -/
structure Core (Board : Type) (pointCount : Nat) where
  board : Board
  turn : Side
  koBan : Vector Bool pointCount
  deriving DecidableEq, Repr

def Core.initial (board : Board) (turn : Side) (pointCount : Nat) : Core Board pointCount :=
  ⟨board, turn, Vector.replicate pointCount false⟩

/-- Each component is positive when it favors the defender. -/
structure Resources where
  passes : Int
  koThreats : Int
  deriving DecidableEq, Repr

def Resources.zero : Resources := ⟨0, 0⟩

def Resources.add (left right : Resources) : Resources :=
  ⟨left.passes + right.passes, left.koThreats + right.koThreats⟩

def Resources.sub (left right : Resources) : Resources :=
  ⟨left.passes - right.passes, left.koThreats - right.koThreats⟩

def Resources.compare (left right : Resources) : Ordering :=
  match Ord.compare left.passes right.passes with
  | .eq => Ord.compare left.koThreats right.koThreats
  | order => order

structure HistoryEntry (Board : Type) (pointCount : Nat) where
  core : Core Board pointCount
  resources : Resources
  move : Move pointCount

structure State (Board : Type) (pointCount : Nat) where
  core : Core Board pointCount
  resources : Resources
  /-- Entries are in chronological order, starting with the root move. -/
  history : List (HistoryEntry Board pointCount)

def State.initial (core : Core Board pointCount) : State Board pointCount :=
  ⟨core, Resources.zero, []⟩

def State.revisit [DecidableEq Board]
    (state : State Board pointCount) : Option (HistoryEntry Board pointCount) :=
  state.history.find? fun entry => decide (entry.core = state.core)

def Game.boardAfter (game : Game Board pointCount) (core : Core Board pointCount) :
    Move pointCount → Option Board
  | .pass => some core.board
  | .play point => game.place core.board core.turn point

def Game.legalMoves (game : Game Board pointCount) (core : Core Board pointCount) :
    List (Move pointCount) :=
  .pass :: ((List.finRange pointCount).map Move.play).filter
    (fun move => (game.boardAfter core move).isSome)

def Core.resourceChange (core : Core Board pointCount) (move : Move pointCount) : Resources :=
  match move, core.turn with
  | .pass, .defense => ⟨1, 0⟩
  | .pass, .attack => ⟨-1, 0⟩
  | .play point, .defense => if core.koBan.get point then ⟨0, -1⟩ else Resources.zero
  | .play point, .attack => if core.koBan.get point then ⟨0, 1⟩ else Resources.zero

private def Game.koBans [DecidableEq Board] (game : Game Board pointCount)
    (before after : Board) (turn : Side) : Vector Bool pointCount :=
  Vector.ofFn fun point => decide (game.place after turn point = some before)

inductive AdvanceResult (Board : Type) (pointCount : Nat) where
  | done (result : BoardResult)
  | next (state : State Board pointCount)

/-- The caller has checked that the current state can continue. -/
private def Game.advanceContinuing [DecidableEq Board] (game : Game Board pointCount)
    (state : State Board pointCount) (move : Move pointCount) :
    Option (AdvanceResult Board pointCount) := do
  let board ← game.boardAfter state.core move
  if let some result := game.terminal board then
    return .done result
  let turn := state.core.turn.opponent
  let koBan := game.koBans state.core.board board turn
  let resources := state.resources.add (state.core.resourceChange move)
  let history := state.history ++ [⟨state.core, state.resources, move⟩]
  return .next ⟨⟨board, turn, koBan⟩, resources, history⟩

/-- A move can be played only before a board terminal or the first revisit. -/
def Game.advance [DecidableEq Board] (game : Game Board pointCount)
    (state : State Board pointCount) (move : Move pointCount) :
    Option (AdvanceResult Board pointCount) :=
  match game.terminal state.core.board, state.revisit with
  | none, none => game.advanceContinuing state move
  | _, _ => none

/-- Each consumption list follows the history from the root to the first revisit. -/
structure TieBreak where
  passes : List Side
  koThreats : List Side
  deriving DecidableEq, Repr

private def Side.defenderSign : Side → Int
  | .attack => -1
  | .defense => 1

/-- Compare the next consumption against zero when one list has ended. -/
private def compareConsumption (score : Side → Int) : List Side → List Side → Ordering
  | [], [] => .eq
  | [], right :: _ => Ord.compare 0 (score right)
  | left :: _, [] => Ord.compare (score left) 0
  | left :: leftRest, right :: rightRest =>
    match Ord.compare (score left) (score right) with
    | .eq => compareConsumption score leftRest rightRest
    | order => order

def TieBreak.compare (left right : TieBreak) : Ordering :=
  match compareConsumption Side.defenderSign left.passes right.passes with
  | .eq => compareConsumption (fun side => -side.defenderSign) left.koThreats right.koThreats
  | order => order

def tieBreak (history : List (HistoryEntry Board pointCount)) : TieBreak :=
  history.foldr (fun entry order =>
    match entry.move with
    | .pass => { order with passes := entry.core.turn :: order.passes }
    | .play point =>
      if entry.core.koBan.get point then
        { order with koThreats := entry.core.turn :: order.koThreats }
      else order) ⟨[], []⟩

inductive Value where
  | dead
  | ko (entryResources : Resources) (tieBreak : TieBreak)
  | alive
  deriving DecidableEq, Repr

def BoardResult.toValue : BoardResult → Value
  | .alive => .alive
  | .dead => .dead

def Value.compare : Value → Value → Ordering
  | .dead, .dead | .alive, .alive => .eq
  | .dead, _ | _, .alive => .lt
  | _, .dead | .alive, _ => .gt
  | .ko left leftTie, .ko right rightTie =>
    match left.compare right with
    | .eq => leftTie.compare rightTie
    | order => order

def revisitValue (initialResources : Resources) (state : State Board pointCount)
    (earlier : HistoryEntry Board pointCount) : Value :=
  let cycleChange := state.resources.sub earlier.resources
  match cycleChange.compare Resources.zero with
  | .gt => .alive
  | .lt => .dead
  | .eq => .ko (initialResources.add earlier.resources) (tieBreak state.history)

private def Side.preferredValue (side : Side) (left right : Value) : Value :=
  match side, left.compare right with
  | .attack, .gt | .defense, .lt => right
  | _, _ => left

private def State.twoPassRevisit [DecidableEq Board] (state : State Board pointCount) : Bool :=
  match state.history.reverse with
  | ⟨_, _, .pass⟩ :: ⟨earlier, _, .pass⟩ :: _ => decide (earlier = state.core)
  | _ => false

private def Game.valueWithPassRevisit [DecidableEq Board] (game : Game Board pointCount)
    (initialResources : Resources) (onPassRevisit : Board → Option Value) :
    Nat → State Board pointCount → Option Value
  | fuel, state => do
    if let some result := game.terminal state.core.board then
      return result.toValue
    if let some earlier := state.revisit then
      if state.twoPassRevisit then
        onPassRevisit state.core.board
      else
        some (revisitValue initialResources state earlier)
    else
      match fuel with
      | 0 => none
      | remaining + 1 => do
        let values ← (game.legalMoves state.core).mapM fun move => do
          match ← game.advanceContinuing state move with
          | .done result => return result.toValue
          | .next nextState =>
            game.valueWithPassRevisit initialResources onPassRevisit remaining nextState
        match values with
        | [] => none
        | first :: rest => some (rest.foldl state.core.turn.preferredValue first)

/-- An upper bound on the number of distinct observations, counting all ko-ban sets. -/
def Game.observationBound (game : Game Board pointCount) : Nat :=
  game.boards.length * 2 * 2 ^ pointCount

/-- Give the attacker the first board move in a fresh search of the agreed board. -/
private def Game.afterPassRevisit [DecidableEq Board] (game : Game Board pointCount)
    (initialResources : Resources) (board : Board) : Option Value := do
  let start := State.initial ⟨board, .attack, game.koBans board board .attack⟩
  let openings := (game.legalMoves start.core).filter fun move => move != .pass
  let values ← openings.mapM fun move => do
    match ← game.advanceContinuing start move with
    | .done result => return result.toValue
    | .next next =>
      game.valueWithPassRevisit initialResources (fun _ => some .alive) (game.observationBound - 1) next
  let neutral := Value.ko Resources.zero ⟨[], []⟩
  return if values.any (fun value => value.compare neutral == .lt) then .dead else .alive

/-- Evaluate within a move limit. The separate pass adjudication has its own observation bound. -/
def Game.valueWithin [DecidableEq Board] (game : Game Board pointCount)
    (initialResources : Resources) : Nat → State Board pointCount → Option Value :=
  game.valueWithPassRevisit initialResources (game.afterPassRevisit initialResources)

def Game.leaf [DecidableEq Board] (game : Game Board pointCount)
    (initialResources : Resources) (state : State Board pointCount) : Option Value :=
  game.valueWithin initialResources 0 state

def Game.solve [DecidableEq Board] (game : Game Board pointCount)
    (initialResources : Resources) (core : Core Board pointCount) : Option Value :=
  game.valueWithin initialResources game.observationBound (State.initial core)

/-- A state is reachable from the root by a sequence of legal continuing moves. -/
inductive Reachable [DecidableEq Board] (game : Game Board pointCount)
    (root : Core Board pointCount) : State Board pointCount → Prop where
  | initial : Reachable game root (State.initial root)
  | next {before after : State Board pointCount} {move : Move pointCount}
      (previous : Reachable game root before)
      (transition : game.advance before move = some (.next after)) :
      Reachable game root after

end Golver.GameModel
