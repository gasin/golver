import GameModel

namespace Golver.GameModel.InfinitePass

inductive PassConsumption where
  | once (side : Side)
  | infinite (first : Side)
  deriving DecidableEq, Repr

private def PassConsumption.first : PassConsumption → Side
  | .once side | .infinite side => side

/-- Equal periodic suffixes can be skipped to their common limit position. -/
def comparePasses (left right : List PassConsumption) : Ordering :=
  match left, right with
  | [], [] => .eq
  | [], b :: _ => compare 0 b.first.defenderSign
  | a :: _, [] => compare a.first.defenderSign 0
  | a :: as, b :: bs =>
    match compare a.first.defenderSign b.first.defenderSign with
    | .lt => .lt
    | .gt => .gt
    | .eq => match a, b with
      | .once _, .infinite side => comparePasses as (.infinite side.opponent :: bs)
      | .infinite side, .once _ => comparePasses (.infinite side.opponent :: as) bs
      | _, _ => comparePasses as bs
termination_by left.length + right.length

structure TieBreak where
  passes : List PassConsumption
  koThreats : List Side
  deriving DecidableEq, Repr

inductive Value where
  | dead
  | ko (entryResources : Resources) (tieBreak : TieBreak)
  | alive
  deriving DecidableEq, Repr

def Value.ofBoardResult : BoardResult → Value
  | .alive => .alive
  | .dead => .dead

def Value.ofFinite : GameModel.Value → Value
  | .alive => .alive
  | .dead => .dead
  | .ko resources tie => .ko resources ⟨tie.passes.map .once, tie.koThreats⟩

def Value.compare : Value → Value → Ordering
  | .dead, .dead | .alive, .alive => .eq
  | .dead, _ | _, .alive => .lt
  | _, .dead | .alive, _ => .gt
  | .ko a left, .ko b right =>
    (a.compare b).then ((comparePasses left.passes right.passes).then
      (compareConsumption (fun side => -side.defenderSign) left.koThreats right.koThreats))

private def preferred (turn : Side) (left right : Value) : Value :=
  match turn, left.compare right with
  | .attack, .gt | .defense, .lt => right
  | _, _ => left

/-- Most boards have a clean two-pass cycle. Abstract games may also have
    self-looping placements that keep a ko ban active across passes. -/
inductive PassSpan where
  | two
  | four
  deriving DecidableEq, Repr

def PassSpan.length : PassSpan → Nat
  | .two => 2
  | .four => 4

structure Interval where
  first : Nat
  span : PassSpan
  deriving DecidableEq, Repr

structure State (Board : Type) (pointCount : Nat) where
  finite : GameModel.State Board pointCount
  /-- Indices in physical history, newest interval first. -/
  intervals : List Interval

def State.initial (core : Core Board pointCount) : State Board pointCount :=
  ⟨GameModel.State.initial core, []⟩

private inductive Choices where
  | all
  | boardOrSettle
  deriving DecidableEq

private inductive Observation where
  | choose (choices : Choices) (marker : Option Interval := none)
  | adjudicate
  | repetition (first : Nat)
  deriving DecidableEq

private def State.observe [DecidableEq Board] (state : State Board pointCount) : Observation := Id.run do
  let history := state.finite.history
  let some first := history.findIdx? (fun entry => decide (entry.core = state.finite.core))
    | return .choose .all
  let period := history.drop first
  if !period.all (fun entry => entry.move == .pass) then
    return .repetition first
  let passRun := history.reverse.takeWhile (fun entry => entry.move == .pass)
  if let some marker := state.intervals.find? (fun m => history.length - passRun.length ≤ m.first) then
    let elapsed := history.length - marker.first
    return match marker.span with
      | .two => if elapsed == 2 then .choose .all else .choose .boardOrSettle
      | .four => if elapsed == 4 || elapsed == 5 then .choose .all else .adjudicate
  if period.length == 2 then
    if period.any (fun entry => entry.core.koBan.toArray.any id) then
      return .choose .all
    -- The next clean pass is available even if an earlier pass cleared a ko ban.
    return .choose .all (some ⟨first, .two⟩)
  if period.length == 4 then return .choose .all (some ⟨first, .four⟩)
  return .repetition first

private def State.mark (state : State Board pointCount) : Option Interval → State Board pointCount
  | none => state
  | some interval => { state with intervals := interval :: state.intervals }

private def Choices.allows (choices : Choices) (move : Move pointCount) : Bool :=
  match choices, move with
  | .boardOrSettle, .pass => false
  | _, _ => true

/-- Recover the chronological consumption order, replacing each marked span by
one alternating pass marker. Interval offsets refer to this history. -/
def makeTieBreak (intervals : List Interval)
    (history : List (HistoryEntry Board pointCount)) : TieBreak :=
  history.zipIdx.foldr (fun (entry, index) order =>
    if intervals.any (fun m => m.first == index) then
      { order with passes := .infinite entry.core.turn :: order.passes }
    else if intervals.any (fun m => m.first < index && index < m.first + m.span.length) then order
    else
      match entry.move with
      | .pass => { order with passes := .once entry.core.turn :: order.passes }
      | .play point =>
        if entry.core.koBan.get point then
          { order with koThreats := entry.core.turn :: order.koThreats }
        else order) ⟨[], []⟩

/-- Score a cycle using the resource balance at its first matching entry and
    the complete consumption order through the closing move. -/
def repeatAt (e : Resources) (state : State Board pointCount)
    (earlier : HistoryEntry Board pointCount) : Value :=
  match (state.finite.resources.sub earlier.resources).compare Resources.zero with
  | .lt => .dead
  | .gt => .alive
  | .eq => .ko (e.add earlier.resources) (makeTieBreak state.intervals state.finite.history)

private def repetitionValue (e : Resources) (state : State Board pointCount) (first : Nat) :
    Option Value :=
  state.finite.history[first]?.map (repeatAt e state)

inductive AdvanceResult (Board : Type) (pointCount : Nat) where
  | done (result : BoardResult)
  | next (state : State Board pointCount)

private def advanceContinuing [DecidableEq Board] (game : Game Board pointCount)
    (state : State Board pointCount) (move : Move pointCount) :
    Option (AdvanceResult Board pointCount) := do
  match ← game.advanceContinuing state.finite move with
  | .done result => return .done result
  | .next next => return .next { state with finite := next }

def advance [DecidableEq Board] (game : Game Board pointCount)
    (state : State Board pointCount) (move : Move pointCount) :
    Option (AdvanceResult Board pointCount) :=
  if (game.terminal state.finite.core.board).isSome then none else
    match state.observe with
    | .choose choices marker =>
      if choices.allows move then advanceContinuing game (state.mark marker) move else none
    | _ => none

def valueWithin [DecidableEq Board] (game : Game Board pointCount) (e : Resources) :
    Nat → State Board pointCount → Option Value
  | fuel, state => do
    if let some result := game.terminal state.finite.core.board then
      return .ofBoardResult result
    let (choices, marker) ← match state.observe with
      | .choose choices marker => pure (choices, marker)
      | .adjudicate => return ← (game.afterPassRevisit e state.finite.core.board).map Value.ofFinite
      | .repetition first => return ← repetitionValue e state first
    let state := state.mark marker
    let moves := (game.legalMoves state.finite.core).filter choices.allows
    let settlement ← match choices with
      | .all => pure []
      | .boardOrSettle => do
        let result ← game.afterPassRevisit e state.finite.core.board
        pure [Value.ofFinite result]
    let boardValues ← match fuel with
      | 0 => if moves.isEmpty then some [] else none
      | remaining + 1 => moves.mapM fun move => do
        match ← advanceContinuing game state move with
        | .done result => return Value.ofBoardResult result
        | .next next => valueWithin game e remaining next
    match settlement ++ boardValues with
    | [] => none
    | first :: rest => some (rest.foldl (preferred state.finite.core.turn) first)

/-- Account for the finite and limit phases of the abstract four-pass fallback. -/
def observationBound (game : Game Board pointCount) : Nat := 3 * game.observationBound

def solve [DecidableEq Board] (game : Game Board pointCount) (e : Resources)
    (core : Core Board pointCount) : Option Value :=
  valueWithin game e (observationBound game) (State.initial core)

theorem compare_finite_passes (a b : List Side) :
    comparePasses (a.map .once) (b.map .once) = compareConsumption Side.defenderSign a b := by
  induction a generalizing b with
  | nil => cases b <;> simp [comparePasses, PassConsumption.first, compareConsumption]
  | cons a as ih =>
    cases b with
    | nil => simp [comparePasses, PassConsumption.first, compareConsumption]
    | cons b bs =>
      simp only [List.map_cons, comparePasses, PassConsumption.first, compareConsumption]
      cases compare a.defenderSign b.defenderSign <;> simp [ih]

theorem compare_infinite_suffix (side : Side) (a b : List PassConsumption) :
    comparePasses (.infinite side :: a) (.infinite side :: b) = comparePasses a b := by
  cases side <;> simp [comparePasses, PassConsumption.first, Side.defenderSign]

theorem compare_pass_pair_before_infinite (side : Side) (a b : List PassConsumption) :
    comparePasses (.once side :: .once side.opponent :: .infinite side :: a)
      (.infinite side :: b) = comparePasses a b := by
  cases side <;> simp [comparePasses, PassConsumption.first, Side.defenderSign, Side.opponent]

theorem two_pass_resource_change (first second : Core Board pointCount)
    (turn : second.turn = first.turn.opponent) :
    (first.resourceChange .pass).add (second.resourceChange .pass) = Resources.zero := by
  cases side : first.turn <;>
    simp [Core.resourceChange, side, turn, Side.opponent, Resources.add, Resources.zero]

section PassChecks

private def followPasses [DecidableEq Board] (game : Game Board pointCount) :
    Nat → State Board pointCount → Option (State Board pointCount)
  | 0, state => some state
  | n + 1, state => do
    let .next next ← advance game state .pass | none
    followPasses game n next

/-- At the nonterminal board the defender can play a stone that kills the
    target. The attacker has no board move, so settlement gives Alive. -/
private def defenderPlacement : Game Bool 1 where
  boards := [false, true]
  covers := by intro b; cases b <;> simp
  terminal := fun b => if b then some .dead else none
  place := fun b side _ => if !b && side == .defense then some true else none

private def passState (banned : Bool) (n : Nat) : Option (State Bool 1) :=
  followPasses defenderPlacement n (.initial ⟨false, .attack, Vector.replicate 1 banned⟩)

private def passOrder (state : State Bool 1) : List PassConsumption :=
  match state.observe with
  | .choose _ marker => (makeTieBreak (state.mark marker).intervals state.finite.history).passes
  | _ => []

-- A clean pair is marked on its first move. The third physical pass is finite.
example : (passState false 2).map passOrder = some [.infinite .attack] := by decide +kernel
example : (passState false 3).map passOrder = some [.infinite .attack, .once .attack] := by decide +kernel

example : (passState false 4).isNone := by decide +kernel

-- The ban-clearing pass stays finite and the third clean pass is available.
example : (passState true 2).map passOrder = some [.once .attack, .once .defense] := by decide +kernel
example : (passState true 3).map passOrder = some [.once .attack, .infinite .defense] := by decide +kernel
example : (passState true 3).map State.observe =
    some (.choose .all (some ⟨1, .two⟩)) := by decide +kernel
example : (passState true 4).map passOrder =
    some [.once .attack, .infinite .defense, .once .defense] := by decide +kernel
example : (passState true 4).map State.observe = some (.choose .boardOrSettle) := by decide +kernel
example : (passState true 5).isNone := by decide +kernel

-- After three clean passes the physical placement is legal and loses. The
-- defender can still choose settlement, preserving Alive.
example :
    ((passState false 3).bind (fun s => advance defenderPlacement s (.play 0))).any
      (fun result => match result with | .done .dead => true | _ => false) := by decide +kernel
example : (passState false 3).bind (valueWithin defenderPlacement .zero 1) = some .alive := by
  decide +kernel

-- With no placements, settlement is available even at zero remaining plies.
private def noPlacements : Game Unit 0 where
  boards := [()]
  covers := by simp
  terminal := fun _ => none
  place := fun _ _ point => point.elim0

example :
    (followPasses noPlacements 3 (.initial (.initial () .attack 0))).bind
      (valueWithin noPlacements .zero 0) = some .alive := by decide +kernel

-- A self-looping placement renews the ban on each pass in this abstract
-- game. Such a cycle uses the four-pass interval and its original adjudication.
private def persistentBan : Game Unit 1 where
  boards := [()]
  covers := by simp
  terminal := fun _ => none
  place := fun _ _ _ => some ()

private def persistentPassState (n : Nat) : Option (State Unit 1) :=
  followPasses persistentBan n (.initial ⟨(), .attack, Vector.replicate 1 true⟩)

example : (persistentPassState 4).map State.observe =
    some (.choose .all (some ⟨0, .four⟩)) := by decide +kernel
example : (persistentPassState 6).map State.observe = some .adjudicate := by decide +kernel

end PassChecks

end Golver.GameModel.InfinitePass
