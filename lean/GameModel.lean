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

private def compareKo : (Resources × TieBreak) → (Resources × TieBreak) → Ordering :=
  compareLex (fun a b => a.1.compare b.1) (fun a b => a.2.compare b.2)

def Value.compare : Value → Value → Ordering
  | .dead, .dead | .alive, .alive => .eq
  | .dead, _ | _, .alive => .lt
  | _, .dead | .alive, _ => .gt
  | .ko left leftTie, .ko right rightTie => compareKo (left, leftTie) (right, rightTie)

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

def State.twoPassRevisit [DecidableEq Board] (state : State Board pointCount) : Bool :=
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

private def Game.passStart [DecidableEq Board] (game : Game Board pointCount)
    (board : Board) : State Board pointCount :=
  State.initial ⟨board, .attack, game.koBans board board .attack⟩

private def Game.passOpenings [DecidableEq Board] (game : Game Board pointCount)
    (board : Board) : List (Move pointCount) :=
  (game.legalMoves (game.passStart board).core).filter fun move => move != .pass

private def Game.passOpeningValue [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (board : Board) (move : Move pointCount) : Option Value := do
  match ← game.advanceContinuing (game.passStart board) move with
  | .done result => return result.toValue
  | .next next =>
    game.valueWithPassRevisit e (fun _ => some .alive) (game.observationBound - 1) next

private def neutralKo : Value := .ko Resources.zero ⟨[], []⟩

/-- Give the attacker the first board move in a fresh search of the agreed board. -/
private def Game.afterPassRevisit [DecidableEq Board] (game : Game Board pointCount)
    (initialResources : Resources) (board : Board) : Option Value := do
  let values ← (game.passOpenings board).mapM (game.passOpeningValue initialResources board)
  return if values.any (fun value => value.compare neutralKo == .lt) then .dead else .alive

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

/-! ## Legal moves and reachable histories -/

theorem Game.mem_legalMoves_iff (game : Game Board pointCount)
    (core : Core Board pointCount) (move : Move pointCount) :
    move ∈ game.legalMoves core ↔ (game.boardAfter core move).isSome = true := by
  cases move with
  | pass => simp [Game.legalMoves, Game.boardAfter]
  | play p => simp [Game.legalMoves, Game.boardAfter, List.mem_filter, List.mem_map,
      List.mem_finRange]

theorem State.revisit_none_iff [DecidableEq Board] (state : State Board pointCount) :
    state.revisit = none ↔ state.core ∉ state.history.map HistoryEntry.core := by
  simp only [State.revisit, List.find?_eq_none, decide_eq_true_eq, List.mem_map]
  constructor
  · intro noRevisit repeated
    obtain ⟨entry, occurs, same⟩ := repeated
    exact noRevisit entry occurs same
  · intro noRevisit entry occurs same
    exact noRevisit ⟨entry, occurs, same⟩

private theorem next_history_and_resources [DecidableEq Board] {game : Game Board pointCount}
    {before after : State Board pointCount} {move : Move pointCount}
    (step : game.advanceContinuing before move = some (.next after)) :
    after.history = before.history ++ [⟨before.core, before.resources, move⟩] ∧
    after.resources = before.resources.add (before.core.resourceChange move) := by
  cases boardAfter : game.boardAfter before.core move with
  | none => simp [Game.advanceContinuing, boardAfter] at step
  | some board =>
    cases boardTerminal : game.terminal board with
    | some result => simp [Game.advanceContinuing, boardAfter, boardTerminal] at step
    | none =>
      simp [Game.advanceContinuing, boardAfter, boardTerminal] at step
      cases step
      exact ⟨rfl, rfl⟩

private theorem next_history [DecidableEq Board] {game : Game Board pointCount}
    {before after : State Board pointCount} {move : Move pointCount}
    (step : game.advanceContinuing before move = some (.next after)) :
    after.history = before.history ++ [⟨before.core, before.resources, move⟩] :=
  (next_history_and_resources step).1

private theorem advance_next_was_continuing [DecidableEq Board] {game : Game Board pointCount}
    {before after : State Board pointCount} {move : Move pointCount}
    (step : game.advance before move = some (.next after)) :
    before.revisit = none ∧ game.advanceContinuing before move = some (.next after) := by
  cases terminal : game.terminal before.core.board with
  | some result => simp [Game.advance, terminal] at step
  | none =>
    cases revisit : before.revisit with
    | some earlier => simp [Game.advance, terminal, revisit] at step
    | none => exact ⟨rfl, by simpa [Game.advance, terminal, revisit] using step⟩

private theorem State.append_core_nodup [DecidableEq Board]
    (state : State Board pointCount) (fresh : state.revisit = none)
    (prior : (state.history.map HistoryEntry.core).Nodup) :
    (state.history.map HistoryEntry.core ++ [state.core]).Nodup := by
  rw [List.nodup_append]
  refine ⟨prior, by simp, ?_⟩
  intro a aMem b bMem same
  have bEq : b = state.core := by simpa using bMem
  exact (state.revisit_none_iff.mp fresh) ((same.trans bEq) ▸ aMem)

theorem Reachable.history_nodup [DecidableEq Board] {game : Game Board pointCount}
    {root : Core Board pointCount} {state : State Board pointCount}
    (reachable : Reachable game root state) :
    (state.history.map HistoryEntry.core).Nodup := by
  induction reachable with
  | initial => simp [State.initial]
  | @next before after move _ step prior =>
    obtain ⟨revisit, advancing⟩ := advance_next_was_continuing step
    rw [next_history advancing]
    simpa only [List.map_append, List.map_cons, List.map_nil] using
      before.append_core_nodup revisit prior

/-- Resource balances equal the signed changes recorded along the play. -/
theorem Reachable.resources_eq_history [DecidableEq Board] {game : Game Board pointCount}
    {root : Core Board pointCount} {state : State Board pointCount}
    (reachable : Reachable game root state) :
    state.resources = state.history.foldl
      (fun resources entry => resources.add (entry.core.resourceChange entry.move)) Resources.zero := by
  induction reachable with
  | initial => rfl
  | @next before after move _ step prior =>
    obtain ⟨history, resources⟩ := next_history_and_resources (advance_next_was_continuing step).2
    rw [history, resources, List.foldl_append, ← prior]
    rfl

theorem Reachable.revisit_index_unique [DecidableEq Board] {game : Game Board pointCount}
    {root : Core Board pointCount} {state : State Board pointCount}
    (reachable : Reachable game root state) {i j : Nat}
    (hi : i < state.history.length) (hj : j < state.history.length)
    (atI : state.history[i].core = state.core) (atJ : state.history[j].core = state.core) :
    i = j := by
  have hi' : i < (state.history.map HistoryEntry.core).length := by simpa using hi
  have hj' : j < (state.history.map HistoryEntry.core).length := by simpa using hj
  apply List.nodup_iff_eq_of_getElem_eq.mp reachable.history_nodup i j hi' hj'
  simpa only [List.getElem_map] using atI.trans atJ.symm


/-! ## Finite observation space -/

private def koBanVectors : (points : Nat) → List (Vector Bool points)
  | 0 => [#v[]]
  | points + 1 =>
    (koBanVectors points).map (·.push false) ++ (koBanVectors points).map (·.push true)

private theorem mem_koBanVectors (ban : Vector Bool points) :
    ban ∈ koBanVectors points := by
  induction points with
  | zero => simp [koBanVectors, Vector.eq_empty (xs := ban)]
  | succ points prior =>
    have popMem := prior ban.pop
    have pushed := ban.push_pop_back
    cases back : ban.back
    · apply List.mem_append_left
      exact List.mem_map.mpr ⟨ban.pop, popMem, by simpa [back] using pushed⟩
    · apply List.mem_append_right
      exact List.mem_map.mpr ⟨ban.pop, popMem, by simpa [back] using pushed⟩

private theorem length_koBanVectors (points : Nat) :
    (koBanVectors points).length = 2 ^ points := by
  induction points with
  | zero => rfl
  | succ points prior =>
    simp [koBanVectors, prior, Nat.pow_succ, Nat.mul_two]

private def Game.observations (game : Game Board pointCount) : List (Core Board pointCount) :=
  game.boards.flatMap fun board =>
    (koBanVectors pointCount).flatMap fun ban => [⟨board, .attack, ban⟩, ⟨board, .defense, ban⟩]

private theorem Game.mem_observations (game : Game Board pointCount)
    (c : Core Board pointCount) : c ∈ game.observations := by
  apply List.mem_flatMap.mpr
  refine ⟨c.board, game.covers c.board, List.mem_flatMap.mpr ?_⟩
  refine ⟨c.koBan, mem_koBanVectors c.koBan, ?_⟩
  cases c with
  | mk board turn ban => cases turn <;> simp

private theorem length_observations_for_bans (board : Board) (bans : List (Vector Bool pointCount)) :
    (bans.flatMap fun ban => ([⟨board, .attack, ban⟩, ⟨board, .defense, ban⟩] :
      List (Core Board pointCount))).length = 2 * bans.length := by
  induction bans with
  | nil => rfl
  | cons ban rest prior =>
    simp only [List.flatMap_cons, List.length_append, List.length_cons, List.length_nil,
      prior, Nat.mul_succ]
    omega

private theorem length_observations_for_boards (points : Nat) (boards : List Board) :
    (boards.flatMap fun board =>
      (koBanVectors points).flatMap fun ban =>
        ([⟨board, .attack, ban⟩, ⟨board, .defense, ban⟩] :
          List (Core Board points))).length = boards.length * (2 * 2 ^ points) := by
  induction boards with
  | nil => simp
  | cons board rest prior =>
    simp only [List.flatMap_cons, List.length_append, length_observations_for_bans,
      length_koBanVectors, List.length_cons, prior, Nat.succ_mul, Nat.add_comm]

private theorem Game.length_observations (game : Game Board pointCount) :
    game.observations.length = game.observationBound := by
  simpa [Game.observations, Game.observationBound, Nat.mul_assoc] using
    length_observations_for_boards pointCount game.boards

/-- Any sequence of distinct observations fits within the evaluator's bound. -/
theorem Game.length_le_observationBound (game : Game Board pointCount)
    {observations : List (Core Board pointCount)} (distinct : observations.Nodup) :
    observations.length ≤ game.observationBound := by
  rw [← game.length_observations]
  exact distinct.length_le_of_subset (fun {c} _ => game.mem_observations c)

/-! ## Sufficiency of the move bound -/

private theorem Game.advanceContinuing_exists [DecidableEq Board] (game : Game Board pointCount)
    (state : State Board pointCount) {move : Move pointCount}
    (legal : move ∈ game.legalMoves state.core) :
    ∃ result, game.advanceContinuing state move = some result := by
  have legalBoard := (game.mem_legalMoves_iff state.core move).mp legal
  cases boardAfter : game.boardAfter state.core move with
  | none => simp [boardAfter] at legalBoard
  | some board =>
    cases terminal : game.terminal board <;>
      simp [Game.advanceContinuing, boardAfter, terminal]

private theorem mapM_option_total {α β : Type} (f : α → Option β) (xs : List α)
    (total : ∀ x ∈ xs, ∃ y, f x = some y) :
    ∃ ys, xs.mapM f = some ys ∧ ys.length = xs.length := by
  induction xs with
  | nil => exact ⟨[], rfl, rfl⟩
  | cons x xs prior =>
    obtain ⟨y, head⟩ := total x (by simp)
    obtain ⟨ys, tail, len⟩ := prior (fun z mem => total z (by simp [mem]))
    exact ⟨y :: ys, by simp [List.mapM_cons, head, tail], by simp [len]⟩

private theorem Game.valueWithPassRevisit_total [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (onPass : Board → Option Value)
    (onPassTotal : ∀ board, ∃ value, onPass board = some value)
    (fuel : Nat) (state : State Board pointCount)
    (distinct : (state.history.map HistoryEntry.core).Nodup)
    (fuelSufficient : game.observationBound ≤ state.history.length + fuel) :
    ∃ value, game.valueWithPassRevisit e onPass fuel state = some value := by
  induction fuel generalizing state with
  | zero =>
    cases terminal : game.terminal state.core.board with
    | some result => simp [Game.valueWithPassRevisit, terminal]
    | none =>
      cases revisit : state.revisit with
      | some earlier =>
        by_cases twoPass : state.twoPassRevisit
        · simpa [Game.valueWithPassRevisit, terminal, revisit, twoPass] using
            onPassTotal state.core.board
        · simp [Game.valueWithPassRevisit, terminal, revisit, twoPass]
      | none =>
        have bound := game.length_le_observationBound (state.append_core_nodup revisit distinct)
        simp only [List.length_append, List.length_map, List.length_cons, List.length_nil] at bound
        omega
  | succ fuel prior =>
    cases terminal : game.terminal state.core.board with
    | some result => simp [Game.valueWithPassRevisit, terminal]
    | none =>
      cases revisit : state.revisit with
      | some earlier =>
        by_cases twoPass : state.twoPassRevisit
        · simpa [Game.valueWithPassRevisit, terminal, revisit, twoPass] using
            onPassTotal state.core.board
        · simp [Game.valueWithPassRevisit, terminal, revisit, twoPass]
      | none =>
        let childValue : Move pointCount → Option Value := fun move => do
          match ← game.advanceContinuing state move with
          | .done result => return result.toValue
          | .next next => game.valueWithPassRevisit e onPass fuel next
        have childrenTotal : ∀ move ∈ game.legalMoves state.core,
            ∃ value, childValue move = some value := by
          intro move legal
          obtain ⟨result, step⟩ := game.advanceContinuing_exists state legal
          cases result with
          | done ended => simp [childValue, step]
          | next next =>
            have history := next_history step
            have nextDistinct : (next.history.map HistoryEntry.core).Nodup := by
              rw [history]
              simpa only [List.map_append, List.map_cons, List.map_nil] using
                state.append_core_nodup revisit distinct
            have enough : game.observationBound ≤ next.history.length + fuel := by
              rw [history]
              simp only [List.length_append, List.length_cons, List.length_nil]
              omega
            simpa [childValue, step] using prior next nextDistinct enough
        obtain ⟨values, evaluated, lengthEq⟩ :=
          mapM_option_total childValue (game.legalMoves state.core) childrenTotal
        cases values with
        | nil => simp [Game.legalMoves] at lengthEq
        | cons first rest =>
          have result : game.valueWithPassRevisit e onPass (fuel + 1) state =
              some (rest.foldl state.core.turn.preferredValue first) := by
            rw [Game.valueWithPassRevisit]
            simp only [terminal, revisit]
            change ((game.legalMoves state.core).mapM childValue >>= fun values =>
              match values with
              | [] => none
              | first :: rest => some (rest.foldl state.core.turn.preferredValue first)) = _
            simp [evaluated]
          exact ⟨_, result⟩

private theorem Game.passOpeningValues_total [DecidableEq Board]
    (game : Game Board pointCount) (e : Resources) (board : Board) :
    ∃ values, (game.passOpenings board).mapM (game.passOpeningValue e board) = some values := by
  let start := game.passStart board
  have childrenTotal : ∀ move ∈ game.passOpenings board,
      ∃ value, game.passOpeningValue e board move = some value := by
    intro move mem
    have legal : move ∈ game.legalMoves start.core := (List.mem_filter.mp mem).1
    obtain ⟨result, step⟩ := game.advanceContinuing_exists start legal
    have advance := step
    change game.advanceContinuing (game.passStart board) move = some result at advance
    cases result with
    | done ended => simp [Game.passOpeningValue, advance]
    | next next =>
      have history := next_history step
      have distinct : (next.history.map HistoryEntry.core).Nodup := by
        simp [history, start, Game.passStart, State.initial]
      have nonemptyBound := game.length_le_observationBound distinct
      have enough : game.observationBound ≤ next.history.length + (game.observationBound - 1) := by
        rw [history]
        simp only [start, Game.passStart, State.initial, List.nil_append, List.length_cons,
          List.length_nil]
        rw [history] at nonemptyBound
        simp only [List.length_map, start, Game.passStart, State.initial, List.nil_append,
          List.length_cons, List.length_nil] at nonemptyBound
        omega
      simpa [Game.passOpeningValue, advance] using
        game.valueWithPassRevisit_total e (fun _ => some .alive) (fun _ => ⟨.alive, rfl⟩)
          (game.observationBound - 1) next distinct enough
  obtain ⟨values, evaluated, _⟩ :=
    mapM_option_total (game.passOpeningValue e board) (game.passOpenings board) childrenTotal
  exact ⟨values, evaluated⟩

private theorem Game.afterPassRevisit_total [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (board : Board) : ∃ value, game.afterPassRevisit e board = some value := by
  obtain ⟨values, evaluated⟩ := game.passOpeningValues_total e board
  simp [Game.afterPassRevisit, evaluated]

/-- A reachable intermediate state has a value when given enough remaining moves. -/
theorem Reachable.value_total [DecidableEq Board] {game : Game Board pointCount}
    {root : Core Board pointCount} {state : State Board pointCount}
    (reachable : Reachable game root state) (e : Resources) (fuel : Nat)
    (enough : game.observationBound ≤ state.history.length + fuel) :
    ∃ value, game.valueWithin e fuel state = some value :=
  game.valueWithPassRevisit_total e (game.afterPassRevisit e) (game.afterPassRevisit_total e)
    fuel state reachable.history_nodup enough

/-- The observation bound suffices both for the game and for its pass adjudications. -/
theorem Game.solve_total [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (root : Core Board pointCount) : ∃ value, game.solve e root = some value := by
  exact game.valueWithPassRevisit_total e (game.afterPassRevisit e) (game.afterPassRevisit_total e)
    game.observationBound (State.initial root) (by simp [State.initial]) (by simp [State.initial])

/-! ## Laws of the value order -/

private theorem compareConsumption_eq_lex (score : Side → Int)
    (nonzero : ∀ side, score side ≠ 0) :
    compareConsumption score = compareOn (fun history : List Side => history.map score ++ [0]) := by
  funext left right
  change compareConsumption score left right =
    List.compareLex Ord.compare (left.map score ++ [0]) (right.map score ++ [0])
  induction left generalizing right with
  | nil =>
    cases right with
    | nil => rfl
    | cons side rest =>
      simp only [compareConsumption, List.map_nil, List.nil_append, List.map_cons,
        List.cons_append, List.compareLex_cons_cons]
      cases result : Ord.compare (0 : Int) (score side) with
      | lt => rfl
      | gt => rfl
      | eq => exact (nonzero side (Std.LawfulEqOrd.eq_of_compare result).symm).elim
  | cons side rest prior =>
    cases right with
    | nil =>
      simp only [compareConsumption, List.map_nil, List.nil_append, List.map_cons,
        List.cons_append, List.compareLex_cons_cons]
      cases result : Ord.compare (score side) (0 : Int) with
      | lt => rfl
      | gt => rfl
      | eq => exact (nonzero side (Std.LawfulEqOrd.eq_of_compare result)).elim
    | cons other tail =>
      simp only [compareConsumption, List.map_cons, List.cons_append, List.compareLex_cons_cons,
        ← prior]
      rfl

private theorem defenderSign_nonzero (side : Side) : side.defenderSign ≠ 0 := by cases side <;> decide
private theorem koSign_nonzero (side : Side) : -side.defenderSign ≠ 0 := by cases side <;> decide

private theorem defenderSign_injective (a b : Side) : a.defenderSign = b.defenderSign → a = b := by
  cases a <;> cases b <;> decide

private theorem koSign_injective (a b : Side) : -a.defenderSign = -b.defenderSign → a = b := by
  cases a <;> cases b <;> decide

private theorem compareConsumption_eq_iff (score : Side → Int)
    (nonzero : ∀ side, score side ≠ 0) (injective : ∀ a b, score a = score b → a = b)
    (a b : List Side) : compareConsumption score a b = .eq ↔ a = b := by
  rw [compareConsumption_eq_lex score nonzero]
  change compare (a.map score ++ [0]) (b.map score ++ [0]) = .eq ↔ a = b
  rw [Std.LawfulEqOrd.compare_eq_iff_eq]
  exact ⟨fun h => (List.map_inj_right injective).mp (List.append_cancel_right h),
    fun h => by rw [h]⟩

private theorem TieBreak.compare_eq_lex :
    TieBreak.compare = compareLex
      (compareConsumption Side.defenderSign ·.passes ·.passes)
      (compareConsumption (fun side => -side.defenderSign) ·.koThreats ·.koThreats) := rfl

instance : Std.TransCmp TieBreak.compare := by
  rw [TieBreak.compare_eq_lex]
  letI : Std.TransCmp (fun a b : TieBreak =>
      compareConsumption Side.defenderSign a.passes b.passes) := by
    simp only [compareConsumption_eq_lex Side.defenderSign defenderSign_nonzero]
    change Std.TransCmp (compareOn (fun tie : TieBreak => tie.passes.map Side.defenderSign ++ [0]))
    infer_instance
  letI : Std.TransCmp (fun a b : TieBreak =>
      compareConsumption (fun side => -side.defenderSign) a.koThreats b.koThreats) := by
    simp only [compareConsumption_eq_lex _ koSign_nonzero]
    change Std.TransCmp (compareOn (fun tie : TieBreak =>
      tie.koThreats.map (fun side => -side.defenderSign) ++ [0]))
    infer_instance
  infer_instance

instance : Std.LawfulEqCmp TieBreak.compare where
  eq_of_compare := by
    intro a b equal
    rw [TieBreak.compare_eq_lex, compareLex_eq_eq] at equal
    obtain ⟨passes, threats⟩ := equal
    have samePasses := (compareConsumption_eq_iff _ defenderSign_nonzero defenderSign_injective
      a.passes b.passes).mp passes
    have sameThreats := (compareConsumption_eq_iff _ koSign_nonzero koSign_injective
      a.koThreats b.koThreats).mp threats
    cases a
    cases b
    cases samePasses
    cases sameThreats
    rfl

private theorem Resources.compare_eq_lex :
    Resources.compare = compareLex (compareOn Resources.passes) (compareOn Resources.koThreats) := rfl

instance : Std.TransCmp Resources.compare := by
  rw [Resources.compare_eq_lex]
  infer_instance

instance : Std.LawfulEqCmp Resources.compare where
  eq_of_compare := by
    intro a b equal
    rw [Resources.compare_eq_lex, compareLex_eq_eq] at equal
    have samePasses := Std.LawfulEqOrd.eq_of_compare equal.1
    have sameThreats := Std.LawfulEqOrd.eq_of_compare equal.2
    cases a
    cases b
    cases samePasses
    cases sameThreats
    rfl

private instance : Std.TransCmp compareKo := by
  letI : Ord Resources := ⟨Resources.compare⟩
  letI : Ord TieBreak := ⟨TieBreak.compare⟩
  letI : Std.TransOrd Resources := inferInstanceAs (Std.TransCmp Resources.compare)
  letI : Std.TransOrd TieBreak := inferInstanceAs (Std.TransCmp TieBreak.compare)
  change Std.TransCmp (compareLex (compareOn (Prod.fst : Resources × TieBreak → Resources))
    (compareOn (Prod.snd : Resources × TieBreak → TieBreak)))
  infer_instance

instance : Std.TransCmp Value.compare where
  eq_swap := by
    intro a b
    cases a <;> cases b <;> first | rfl | exact Std.OrientedCmp.eq_swap (cmp := compareKo)
  isLE_trans := by
    intro a b c ab bc
    cases a <;> cases b <;> cases c <;> simp [Value.compare] at *
    exact Std.TransCmp.isLE_trans (cmp := compareKo) ab bc

instance : Std.LawfulEqCmp Value.compare where
  eq_of_compare := by
    intro a b equal
    cases a <;> cases b <;> simp [Value.compare, compareKo, compareLex_eq_eq] at *
    exact equal

/-- Adding the same initial consumption to both candidates does not affect their order. -/
theorem TieBreak.compare_common_prefix (commonPrefix left right : TieBreak) :
    TieBreak.compare
      ⟨commonPrefix.passes ++ left.passes, commonPrefix.koThreats ++ left.koThreats⟩
      ⟨commonPrefix.passes ++ right.passes, commonPrefix.koThreats ++ right.koThreats⟩ =
    TieBreak.compare left right := by
  have common (score : Side → Int) (xs a b : List Side) :
      compareConsumption score (xs ++ a) (xs ++ b) = compareConsumption score a b := by
    induction xs with
    | nil => rfl
    | cons side rest prior =>
      change compareConsumption score (side :: (rest ++ a)) (side :: (rest ++ b)) = _
      simp [compareConsumption, Std.ReflCmp.compare_self, prior]
  simp only [TieBreak.compare, common]

/-! ## Choosing an extremal child -/

/-- The first value is at least as good as the second for this side. -/
def Side.atLeast (side : Side) (first second : Value) : Prop :=
  match side with
  | .attack => (first.compare second).isLE
  | .defense => (second.compare first).isLE

private theorem Side.atLeast_refl (side : Side) (value : Value) : side.atLeast value value := by
  cases side <;> simp [Side.atLeast, Std.ReflCmp.compare_self]

private theorem Side.atLeast_trans {side : Side} {a b c : Value}
    (ab : side.atLeast a b) (bc : side.atLeast b c) : side.atLeast a c := by
  cases side with
  | attack => exact Std.TransCmp.isLE_trans (cmp := Value.compare) ab bc
  | defense => exact Std.TransCmp.isLE_trans (cmp := Value.compare) bc ab

private theorem Side.preferredValue_best (side : Side) (left right : Value) :
    side.atLeast (side.preferredValue left right) left ∧
    side.atLeast (side.preferredValue left right) right := by
  have reverse := Std.OrientedCmp.eq_swap (cmp := Value.compare) (a := right) (b := left)
  cases side <;> cases compared : left.compare right <;>
    simp [Side.preferredValue, Side.atLeast, compared, reverse, Std.ReflCmp.compare_self]

private theorem Side.preferredValue_is_choice (side : Side) (left right : Value) :
    side.preferredValue left right = left ∨ side.preferredValue left right = right := by
  cases side <;> cases compared : left.compare right <;>
    simp [Side.preferredValue, compared]

private theorem Side.fold_preferred_best (side : Side) (first : Value) (rest : List Value) :
    let best := rest.foldl side.preferredValue first
    best ∈ first :: rest ∧ ∀ other ∈ first :: rest, side.atLeast best other := by
  induction rest generalizing first with
  | nil => simp [Side.atLeast_refl]
  | cons second tail prior =>
    let selected := side.preferredValue first second
    obtain ⟨selectedFirst, selectedSecond⟩ := side.preferredValue_best first second
    have ih := prior selected
    change let best := tail.foldl side.preferredValue selected
           best ∈ first :: second :: tail ∧
             ∀ other ∈ first :: second :: tail, side.atLeast best other
    refine ⟨?_, ?_⟩
    · rcases List.mem_cons.mp ih.1 with same | inTail
      · rcases side.preferredValue_is_choice first second with chosen | chosen
        · exact List.mem_cons.mpr (.inl (same.trans chosen))
        · exact List.mem_cons.mpr (.inr (List.mem_cons.mpr (.inl (same.trans chosen))))
      · exact List.mem_cons.mpr (.inr (List.mem_cons.mpr (.inr inTail)))
    · intro other member
      have bestSelected := ih.2 selected (by simp)
      rcases List.mem_cons.mp member with same | remaining
      · subst other
        exact Side.atLeast_trans (side := side) bestSelected selectedFirst
      · rcases List.mem_cons.mp remaining with same | inTail
        · subst other
          exact Side.atLeast_trans (side := side) bestSelected selectedSecond
        · exact ih.2 other (List.mem_cons_of_mem _ inTail)

private theorem Side.fold_preferred_goal (turn side : Side) (goal : Value → Prop)
    (monotone : ∀ a b, side.atLeast b a → goal a → goal b) (first : Value) (rest : List Value) :
    goal (rest.foldl turn.preferredValue first) ↔
      if turn = side then ∃ value ∈ first :: rest, goal value
      else ∀ value ∈ first :: rest, goal value := by
  obtain ⟨chosen, best⟩ := turn.fold_preferred_best first rest
  by_cases same : turn = side
  · subst turn
    rw [ite_eq_left rfl]
    exact ⟨fun h => ⟨_, chosen, h⟩, fun ⟨v, mem, h⟩ => monotone v _ (best v mem) h⟩
  · rw [ite_eq_right same]
    refine ⟨?_, fun all => all _ chosen⟩
    intro h v mem
    apply monotone _ v _ h
    have other : turn = side.opponent := by cases turn <;> cases side <;> simp_all [Side.opponent]
    rw [other] at best ⊢
    have bound := best v mem
    cases side <;> exact bound

private theorem mapM_option_mem {α β : Type} {f : α → Option β} {xs : List α} {ys : List β}
    (evaluated : xs.mapM f = some ys) (y : β) :
    y ∈ ys ↔ ∃ x ∈ xs, f x = some y := by
  induction xs generalizing ys with
  | nil =>
    simp at evaluated
    subst ys
    simp
  | cons first rest prior =>
    cases head : f first with
    | none => simp [List.mapM_cons, head] at evaluated
    | some value =>
      cases tail : rest.mapM f with
      | none => simp [List.mapM_cons, head, tail] at evaluated
      | some values =>
        simp [List.mapM_cons, head, tail] at evaluated
        subst ys
        rw [List.mem_cons, prior tail]
        constructor
        · rintro (rfl | ⟨x, mem, hx⟩)
          · exact ⟨first, by simp, head⟩
          · exact ⟨x, List.mem_cons_of_mem _ mem, hx⟩
        · rintro ⟨x, mem, hx⟩
          rcases List.mem_cons.mp mem with rfl | inTail
          · exact .inl (Option.some.inj (hx.symm.trans head))
          · exact .inr ⟨x, inTail, hx⟩

private theorem mapM_option_each {α β : Type} {f : α → Option β} {xs : List α} {ys : List β}
    (evaluated : xs.mapM f = some ys) {x : α} (mem : x ∈ xs) : ∃ y, f x = some y := by
  induction xs generalizing ys with
  | nil => simp at mem
  | cons first rest prior =>
    cases head : f first with
    | none => simp [List.mapM_cons, head] at evaluated
    | some value =>
      cases tail : rest.mapM f with
      | none => simp [List.mapM_cons, head, tail] at evaluated
      | some values =>
        rcases List.mem_cons.mp mem with rfl | inTail
        · exact ⟨value, head⟩
        · exact prior tail inTail

/-! ## Semantics of strategies -/

/-- A strategy chooses at its own nodes and must handle every legal opposing move. -/
private def Game.canForceWithPassRevisit [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (onPass : Board → Option Value) (side : Side) (goal : Value → Prop) :
    Nat → State Board pointCount → Prop
  | fuel, state =>
    match game.terminal state.core.board with
    | some result => goal result.toValue
    | none =>
      match state.revisit with
      | some earlier =>
        if state.twoPassRevisit then
          ∃ value, onPass state.core.board = some value ∧ goal value
        else
          goal (revisitValue e state earlier)
      | none =>
        match fuel with
        | 0 => False
        | remaining + 1 =>
          let child := fun move =>
            match game.advanceContinuing state move with
            | none => False
            | some (.done result) => goal result.toValue
            | some (.next next) => game.canForceWithPassRevisit e onPass side goal remaining next
          if state.core.turn = side then ∃ move ∈ game.legalMoves state.core, child move
          else ∀ move ∈ game.legalMoves state.core, child move

private theorem Game.valueWithPassRevisit_force_iff [DecidableEq Board]
    (game : Game Board pointCount) (e : Resources) (onPass : Board → Option Value)
    (side : Side) (goal : Value → Prop)
    (monotone : ∀ a b, side.atLeast b a → goal a → goal b)
    (fuel : Nat) (state : State Board pointCount) (value : Value)
    (evaluated : game.valueWithPassRevisit e onPass fuel state = some value) :
    goal value ↔ game.canForceWithPassRevisit e onPass side goal fuel state := by
  induction fuel generalizing state value
  all_goals
    rw [Game.canForceWithPassRevisit]
    rw [Game.valueWithPassRevisit] at evaluated
    cases terminal : game.terminal state.core.board
  all_goals
    try solve
      | simp [terminal] at evaluated ⊢
        rw [evaluated]
  all_goals
    simp only [terminal] at evaluated ⊢
    cases revisit : state.revisit
  all_goals
    try solve
      | by_cases passes : state.twoPassRevisit
        · simp [revisit, passes] at evaluated ⊢
          rw [evaluated]
          simp
        · simp [revisit, passes] at evaluated ⊢
          rw [evaluated]
  all_goals simp only [revisit] at evaluated ⊢
  case zero.none.none => cases evaluated
  case succ.none.none remaining prior =>
    let evaluateChild : Move pointCount → Option Value := fun move => do
      match ← game.advanceContinuing state move with
      | .done result => return result.toValue
      | .next next => game.valueWithPassRevisit e onPass remaining next
    let forceChild : Move pointCount → Prop := fun move =>
      match game.advanceContinuing state move with
      | none => False
      | some (.done result) => goal result.toValue
      | some (.next next) => game.canForceWithPassRevisit e onPass side goal remaining next
    change ((game.legalMoves state.core).mapM evaluateChild >>= fun values =>
      match values with
      | [] => none
      | first :: rest => some (rest.foldl state.core.turn.preferredValue first)) = some value
      at evaluated
    change goal value ↔
      if state.core.turn = side then ∃ move ∈ game.legalMoves state.core, forceChild move
      else ∀ move ∈ game.legalMoves state.core, forceChild move
    have childCorrect (move : Move pointCount) (v : Value) (result : evaluateChild move = some v) :
        goal v ↔ forceChild move := by
      cases transition : game.advanceContinuing state move with
      | none => simp [evaluateChild, transition] at result
      | some progress =>
        cases progress with
        | done done =>
          simp [evaluateChild, transition] at result
          simp [forceChild, transition, result]
        | next next =>
          exact (prior next v (by simpa [evaluateChild, transition] using result)).trans
            (by simp [forceChild, transition])
    cases allResults : (game.legalMoves state.core).mapM evaluateChild with
    | none => simp [allResults] at evaluated
    | some values =>
      cases values with
      | nil => simp [allResults] at evaluated
      | cons first rest =>
        simp [allResults] at evaluated
        rw [← evaluated, state.core.turn.fold_preferred_goal side goal monotone]
        by_cases own : state.core.turn = side
        · simp only [ite_eq_left own]
          constructor
          · rintro ⟨v, mem, holds⟩
            obtain ⟨move, legal, result⟩ := (mapM_option_mem allResults v).mp mem
            exact ⟨move, legal, (childCorrect move v result).mp holds⟩
          · rintro ⟨move, legal, holds⟩
            obtain ⟨v, result⟩ := mapM_option_each allResults legal
            exact ⟨v, (mapM_option_mem allResults v).mpr ⟨move, legal, result⟩,
              (childCorrect move v result).mpr holds⟩
        · simp only [ite_eq_right own]
          constructor
          · intro all move legal
            obtain ⟨v, result⟩ := mapM_option_each allResults legal
            exact (childCorrect move v result).mp (all v
              ((mapM_option_mem allResults v).mpr ⟨move, legal, result⟩))
          · intro all v mem
            obtain ⟨move, legal, result⟩ := (mapM_option_mem allResults v).mp mem
            exact (childCorrect move v result).mpr (all move legal)

def Game.CanForce [DecidableEq Board] (game : Game Board pointCount) (e : Resources)
    (root : Core Board pointCount) (side : Side) (goal : Value → Prop) : Prop :=
  game.canForceWithPassRevisit e (game.afterPassRevisit e) side goal
    game.observationBound (State.initial root)

/-- The computed value satisfies precisely the monotone goals the side can force. -/
theorem Game.solve_force_iff [DecidableEq Board] (game : Game Board pointCount) (e : Resources)
    (root : Core Board pointCount) (side : Side) (goal : Value → Prop)
    (monotone : ∀ a b, side.atLeast b a → goal a → goal b) {value : Value}
    (evaluated : game.solve e root = some value) :
    goal value ↔ game.CanForce e root side goal :=
  game.valueWithPassRevisit_force_iff e (game.afterPassRevisit e) side goal monotone
    game.observationBound (State.initial root) value evaluated

/-- The defender can force at least the returned value and the attacker at most that value. -/
theorem Game.solve_guarantees [DecidableEq Board] (game : Game Board pointCount) (e : Resources)
    (root : Core Board pointCount) {value : Value} (evaluated : game.solve e root = some value) :
    game.CanForce e root .defense (fun v => Side.defense.atLeast v value) ∧
    game.CanForce e root .attack (fun v => Side.attack.atLeast v value) := by
  constructor
  · exact (game.solve_force_iff e root .defense _ (fun _ _ => Side.atLeast_trans) evaluated).mp
      (Side.defense.atLeast_refl value)
  · exact (game.solve_force_iff e root .attack _ (fun _ _ => Side.atLeast_trans) evaluated).mp
      (Side.attack.atLeast_refl value)

/-! ## Adjudication after mutual passes -/

private def belowNeutral (value : Value) : Prop := value.compare neutralKo = .lt

private def Game.passOpeningCanForce [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (board : Board) (move : Move pointCount) : Prop :=
  match game.advanceContinuing (game.passStart board) move with
  | none => False
  | some (.done result) => belowNeutral result.toValue
  | some (.next next) =>
    game.canForceWithPassRevisit e (fun _ => some .alive) .attack belowNeutral
      (game.observationBound - 1) next

/-- After mutual passes, the attacker has a board move and a strategy that forces below neutral ko. -/
def Game.CanForceAfterPasses [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (board : Board) : Prop :=
  ∃ move ∈ game.passOpenings board, game.passOpeningCanForce e board move

private theorem Game.passOpening_force_iff [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (board : Board) (move : Move pointCount) (v : Value)
    (evaluated : game.passOpeningValue e board move = some v) :
    belowNeutral v ↔ game.passOpeningCanForce e board move := by
  cases step : game.advanceContinuing (game.passStart board) move with
  | none => simp [Game.passOpeningValue, step] at evaluated
  | some result =>
    cases result with
    | done done =>
      simp [Game.passOpeningValue, step] at evaluated
      simp [Game.passOpeningCanForce, step, evaluated]
    | next next =>
      have monotone : ∀ a b, Side.attack.atLeast b a → belowNeutral a → belowNeutral b :=
        fun _ _ better lower => Std.TransCmp.lt_of_isLE_of_lt (cmp := Value.compare) better lower
      have result := game.valueWithPassRevisit_force_iff e (fun _ => some .alive) .attack
        belowNeutral monotone (game.observationBound - 1) next v
        (by simpa [Game.passOpeningValue, step] using evaluated)
      simpa [Game.passOpeningCanForce, step] using result

private theorem Game.afterPassRevisit_spec [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (board : Board) :
    (game.afterPassRevisit e board = some .dead ↔ game.CanForceAfterPasses e board) ∧
    (game.afterPassRevisit e board = some .alive ↔ ¬ game.CanForceAfterPasses e board) := by
  obtain ⟨values, evaluated⟩ := game.passOpeningValues_total e board
  have favorable : values.any (fun v => v.compare neutralKo == .lt) = true ↔
      game.CanForceAfterPasses e board := by
    rw [List.any_eq_true, Game.CanForceAfterPasses]
    constructor
    · rintro ⟨v, inValues, low⟩
      obtain ⟨move, legal, result⟩ := (mapM_option_mem evaluated v).mp inValues
      exact ⟨move, legal, (game.passOpening_force_iff e board move v result).mp (by simpa [belowNeutral] using low)⟩
    · rintro ⟨move, legal, force⟩
      obtain ⟨v, result⟩ := mapM_option_each evaluated legal
      have low := (game.passOpening_force_iff e board move v result).mpr force
      exact ⟨v, (mapM_option_mem evaluated v).mpr ⟨move, legal, result⟩, by simpa [belowNeutral] using low⟩
  have computed : game.afterPassRevisit e board =
      some (if values.any (fun v => v.compare neutralKo == .lt) then .dead else .alive) := by
    rw [Game.afterPassRevisit, evaluated]
    rfl
  rw [computed]
  cases found : values.any (fun v => v.compare neutralKo == .lt) <;>
    simp [found] at favorable <;> simp [favorable]

theorem State.twoPassRevisit_has_earlier [DecidableEq Board] (state : State Board pointCount)
    (passes : state.twoPassRevisit = true) : ∃ earlier, state.revisit = some earlier := by
  have member : state.core ∈ state.history.map HistoryEntry.core := by
    unfold State.twoPassRevisit at passes
    split at passes
    · rename_i lastCore lastResources earlier earlierResources tail reversed
      have previousPass : (⟨earlier, earlierResources, .pass⟩ : HistoryEntry Board pointCount) ∈
          state.history := by
        rw [← List.mem_reverse, reversed]
        simp
      exact List.mem_map.mpr ⟨_, previousPass, of_decide_eq_true passes⟩
    · exact Bool.false_ne_true passes |>.elim
  cases revisit : state.revisit with
  | some earlier => exact ⟨earlier, rfl⟩
  | none => exact (state.revisit_none_iff.mp revisit member).elim

/-- On a continuing board, mutual passes are dead exactly when the attacker can force a favorable
opening. Otherwise the same pass adjudication returns alive. -/
theorem Game.two_pass_leaf_spec [DecidableEq Board] (game : Game Board pointCount) (e : Resources)
    (state : State Board pointCount) (nonterminal : game.terminal state.core.board = none)
    (passes : state.twoPassRevisit = true) :
    (game.leaf e state = some .dead ↔ game.CanForceAfterPasses e state.core.board) ∧
    (game.leaf e state = some .alive ↔ ¬ game.CanForceAfterPasses e state.core.board) := by
  obtain ⟨earlier, revisit⟩ := state.twoPassRevisit_has_earlier passes
  simpa [Game.leaf, Game.valueWithin, Game.valueWithPassRevisit, nonterminal, revisit, passes] using
    game.afterPassRevisit_spec e state.core.board

/-! ## Meaning of the three result categories -/

theorem Game.solve_alive_iff [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (root : Core Board pointCount) :
    game.solve e root = some .alive ↔ game.CanForce e root .defense (· = .alive) := by
  obtain ⟨value, evaluated⟩ := game.solve_total e root
  rw [evaluated, Option.some.injEq]
  apply game.solve_force_iff e root .defense _ _ evaluated
  intro a b better alive
  subst a
  cases b <;> simp [Side.atLeast, Value.compare] at better ⊢

theorem Game.solve_dead_iff [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (root : Core Board pointCount) :
    game.solve e root = some .dead ↔ game.CanForce e root .attack (· = .dead) := by
  obtain ⟨value, evaluated⟩ := game.solve_total e root
  rw [evaluated, Option.some.injEq]
  apply game.solve_force_iff e root .attack _ _ evaluated
  intro a b better dead
  subst a
  cases b <;> simp [Side.atLeast, Value.compare] at better ⊢

theorem Game.solve_ko_iff [DecidableEq Board] (game : Game Board pointCount)
    (e : Resources) (root : Core Board pointCount) :
    (∃ resources order, game.solve e root = some (.ko resources order)) ↔
      (¬game.CanForce e root .defense (· = .alive)) ∧
      (¬game.CanForce e root .attack (· = .dead)) := by
  rw [← game.solve_alive_iff, ← game.solve_dead_iff]
  obtain ⟨value, evaluated⟩ := game.solve_total e root
  cases value <;> simp [evaluated]

end Golver.GameModel
