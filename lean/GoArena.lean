import ContinuingPlay
import PlayableMoves
import OmegaArena

/-! Enumerate the uncut move graph and an optional finite observation memory.
A terminal is represented by an absorbing result. Physical legality, turn, and
ko-threat cost use the same rules as ContinuingPlay, including at revisits. -/
namespace Golver.GameModel.GoArena

variable {B : Type} {n k : Nat} [DecidableEq B]

inductive Node (B : Type) (n : Nat) where
  | terminal (result : BoardResult)
  | live (core : Core B n)
  deriving DecidableEq, Repr

abbrev Vertex (B : Type) (n k : Nat) := Node B n × Fin k

/-- Read the tagged action and its pre-move core. The signed change is
`PlayableMoves.Action.cost`; the memory update has no effect on legality. -/
abbrev Monitor (B : Type) (n k : Nat) :=
  Fin k → Core B n → PlayableMoves.Action n → Fin k

def observe : AdvanceResult B n → Node B n
  | .done r => .terminal r
  | .next s => .live s.core

def initial (g : Game B n) (s : State B n) (memory : Fin k) : Vertex B n k :=
  ((g.terminal s.core.board).elim (.live s.core) Node.terminal, memory)

def step (g : Game B n) (update : Monitor B n k) (v : Vertex B n k)
    (m : Move n) : Option (Vertex B n k) :=
  match v.1 with
  | .terminal _ => some v
  | .live c => (g.advanceContinuing (State.initial c) m).map fun a =>
      (observe a, update v.2 c (PlayableMoves.tag c m))

private theorem project_step (g : Game B n) (s : State B n) (m : Move n) :
    (g.advanceContinuing (State.initial s.core) m).map observe =
    (g.advanceContinuing s m).map observe := by
  cases b : g.boardAfter s.core m with
  | none => simp [State.initial, Game.advanceContinuing, b]
  | some board =>
    cases t : g.terminal board <;> simp [State.initial, Game.advanceContinuing, b, t, observe]

def next (g : Game B n) (update : Monitor B n k) (v : Vertex B n k) : List (Vertex B n k) :=
  match v.1 with
  | .terminal _ => [v]
  | .live c => (g.legalMoves c).filterMap (step g update v)

/-- Initialize a finite monitor from the complete chronological physical history
when starting the state solver partway through a problem. -/
def memoryOfHistory (update : Monitor B n k) (initialMemory : Fin k)
    (history : List (HistoryEntry B n)) : Fin k :=
  history.foldl (fun acc e => update acc e.core (PlayableMoves.tag e.core e.move)) initialMemory

theorem memory_after_move (g : Game B n) (update : Monitor B n k) (initialMemory : Fin k)
    (s t : State B n) (m : Move n) (h : g.advanceContinuing s m = some (.next t)) :
    memoryOfHistory update initialMemory t.history =
      update (memoryOfHistory update initialMemory s.history) s.core (PlayableMoves.tag s.core m) := by
  cases b : g.boardAfter s.core m with
  | none => simp [Game.advanceContinuing,b] at h
  | some board =>
    cases r : g.terminal board with
    | some res => simp [Game.advanceContinuing,b,r] at h
    | none =>
      simp [Game.advanceContinuing,b,r] at h
      subst t
      simp [memoryOfHistory,List.foldl_append]

/-- The last physical placement still updates the monitor when it reaches a
board terminal; all later dummy intentions leave this terminal memory intact. -/
theorem memory_on_terminal (g : Game B n) (update : Monitor B n k) (mem : Fin k)
    (s : State B n) (m : Move n) (r : BoardResult) (h : g.advanceContinuing s m = some (.done r)) :
    step g update (.live s.core,mem) m =
      some (.terminal r, update mem s.core (PlayableMoves.tag s.core m)) := by
  have eq := project_step g s m
  rw [h] at eq
  unfold step
  simp only
  cases hx : g.advanceContinuing (State.initial s.core) m with
  | none => simp [hx] at eq
  | some a =>
    obtain projection : observe a = .terminal r := Option.some.inj (by simpa only [hx,Option.map_some,observe] using eq)
    simp [projection]

@[simp] theorem absorbing_memory (g : Game B n) (update : Monitor B n k) (r : BoardResult)
    (mem : Fin k) (ignored : Move n) : step g update (.terminal r, mem) ignored = some (.terminal r,mem) := rfl

theorem edge_iff (g : Game B n) (update : Monitor B n k) (v w : Vertex B n k) :
    w ∈ next g update v ↔ ∃ m, step g update v m = some w := by
  rcases v with ⟨t, mem⟩
  cases t with
  | terminal r =>
    simp [next, step, eq_comm]
    exact ⟨fun h => ⟨.pass, h⟩, fun ⟨_, h⟩ => h⟩
  | live c =>
    simp only [next, List.mem_filterMap]
    constructor
    · rintro ⟨m, _, h⟩; exact ⟨m,h⟩
    · rintro ⟨m,h⟩
      refine ⟨m, (g.mem_legalMoves_iff c m).2 ?_, h⟩
      cases b : g.boardAfter c m with
      | none => simp [step, Game.advanceContinuing, State.initial, b] at h
      | some b => rfl

theorem live_next (g : Game B n) (update : Monitor B n k) (v : Vertex B n k) :
    next g update v ≠ [] := by
  have avail : ∃ w, step g update v .pass = some w := by
    rcases v with ⟨a, mem⟩
    cases a with
    | terminal r => exact ⟨_,rfl⟩
    | live c =>
      cases h : g.terminal c.board <;>
        simp [step, Game.advanceContinuing, State.initial, Game.boardAfter, h]
  obtain ⟨w, hw⟩ := avail
  have member := (edge_iff g update v w).2 ⟨.pass, hw⟩
  intro empty
  simp [empty] at member

def vertices (g : Game B n) (k : Nat) : List (Vertex B n k) :=
  (([.terminal .dead, .terminal .alive] : List (Node B n)) ++
    g.observations.map Node.live).flatMap fun v =>
      (List.finRange k).map fun mem => (v, mem)

omit [DecidableEq B] in
theorem covers (g : Game B n) (v : Vertex B n k) : v ∈ vertices g k := by
  rcases v with ⟨a, mem⟩
  simp only [vertices, List.mem_flatMap, List.mem_map]
  refine ⟨a, ?_, mem, List.mem_finRange _, rfl⟩
  cases a with
  | terminal r => cases r <;> simp
  | live c => simp [g.mem_observations c]

def encode (g : Game B n) (v : Vertex B n k) : Fin (vertices g k).length :=
  ⟨(vertices g k).idxOf v, List.idxOf_lt_length_iff.mpr (covers g v)⟩

def decode (g : Game B n) (i : Fin (vertices g k).length) : Vertex B n k :=
  (vertices g k)[i]

@[simp] theorem decode_encode (g : Game B n) (v : Vertex B n k) : decode g (encode g v) = v := by
  apply List.getElem_idxOf

def compile (g : Game B n) (update : Monitor B n k) : Golver.OmegaGame.Arena (vertices g k).length where
  defender i := match (decode g i).1 with
    | .terminal _ => false
    | .live c => decide (c.turn = .defense)
  next i := (next g update (decode g i)).map (encode g)
  live i := by simpa using live_next g update (decode g i)

def follow (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (moves : Nat → Move n) : Nat → Option (Vertex B n k)
  | 0 => some (initial g s mem)
  | t+1 => (follow g update s mem moves t).bind fun v => step g update v (moves t)

/-- Erasing finite monitor data yields exactly the actual physical run,
including illegal moves and absorbing board terminals. -/
theorem follow_projects (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (moves : Nat → Move n) (t : Nat) :
    (follow g update s mem moves t).map Prod.fst =
      (ContinuingPlay.run g s moves t).map observe := by
  induction t with
  | zero => cases r : g.terminal s.core.board <;> simp [follow, initial, ContinuingPlay.run, r, observe]
  | succ t ih =>
    cases f : follow g update s mem moves t with
    | none =>
      cases p : ContinuingPlay.run g s moves t <;> simp_all [follow, ContinuingPlay.run]
    | some v =>
      cases p : ContinuingPlay.run g s moves t with
      | none => simp_all
      | some a =>
        cases a with
        | done r =>
          simp only [f, p, Option.map_some, observe, Option.some.injEq] at ih
          simp [follow, f, step, ih, ContinuingPlay.run, p, observe]
        | next u =>
          simp only [f, p, Option.map_some, observe, Option.some.injEq] at ih
          simpa [follow, f, step, ih, ContinuingPlay.run, p, Function.comp_def] using
            project_step g u (moves t)

def Path (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (x : Nat → Fin (vertices g k).length) : Prop :=
  x 0 = encode g (initial g s mem) ∧ ∀ i, x (i+1) ∈ (compile g update).next (x i)

/-- Every legal physical stream has a corresponding path in the finite game.
The witness is not restricted to positional strategies or periodic paths. -/
theorem path_of_legal (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (moves : Nat → Move n) (legal : ContinuingPlay.Legal g s moves) :
    ∃ x, Path g update s mem x ∧ ∀ i, follow g update s mem moves i = some (decode g (x i)) := by
  classical
  have existsV (i) : ∃ v, follow g update s mem moves i = some v := by
    have proj := follow_projects g update s mem moves i
    cases f : follow g update s mem moves i with
    | some v => exact ⟨v, rfl⟩
    | none =>
      cases p : ContinuingPlay.run g s moves i with
      | none => exact (legal i p).elim
      | some a => simp [f,p] at proj
  let v (i : Nat) := (existsV i).choose
  have seen (i) : follow g update s mem moves i = some (v i) := (existsV i).choose_spec
  refine ⟨fun i => encode g (v i), ⟨?_,?_⟩, fun i => by simpa using seen i⟩
  · exact congrArg (encode g) (Option.some.inj (seen 0)).symm
  · intro i
    have nextV := seen (i+1)
    rw [follow,seen i] at nextV
    simp only [compile,decode_encode,List.mem_map]
    exact ⟨v (i+1), (edge_iff ..).2 ⟨moves i,nextV⟩,rfl⟩

/-- Conversely, each path of the compiled arena lifts to a legal physical
stream producing every observed node and memory state along that path. -/
theorem legal_of_path (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (x : Nat → Fin (vertices g k).length) (path : Path g update s mem x) :
    ∃ moves, ContinuingPlay.Legal g s moves ∧
      ∀ i, follow g update s mem moves i = some (decode g (x i)) := by
  classical
  have edge (i) : ∃ m, step g update (decode g (x i)) m = some (decode g (x (i+1))) := by
    obtain ⟨w, admissible, hw⟩ := List.mem_map.mp (path.2 i)
    rw [← hw, decode_encode]
    exact (edge_iff ..).1 admissible
  let moves (i : Nat) := (edge i).choose
  have follows (i) : follow g update s mem moves i = some (decode g (x i)) := by
    induction i with
    | zero => simp [follow, path.1]
    | succ i ih => simpa only [follow, ih, Option.bind_some] using (edge i).choose_spec
  refine ⟨moves, ?_, follows⟩
  intro i invalid
  have h := follow_projects g update s mem moves i
  simp [follows i, invalid] at h

open Golver.OmegaGame

/-- Obtain an actual move implementing the selected successor. Different
legal moves leading to that observed successor are interchangeable for this
finite-observation game. At an absorbing terminal we return a dummy pass. -/
def policyMove (g : Game B n) (update : Monitor B n k) (p : Policy (compile g update))
    (v : Vertex B n k) : Move n :=
  let choices : List (Move n) := match v.1 with | .terminal _ => [.pass] | .live c => g.legalMoves c
  (choices.find? fun m =>
    (step g update v m).map (encode g) == some (p.move (encode g v))).getD .pass

theorem policyMove_step (g : Game B n) (update : Monitor B n k)
    (p : Policy (compile g update)) (v : Vertex B n k) :
    (step g update v (policyMove g update p v)).map (encode g) =
      some (p.move (encode g v)) := by
  let choices : List (Move n) := match v.1 with | .terminal _ => [.pass] | .live c => g.legalMoves c
  let test := fun m => (step g update v m).map (encode g) == some (p.move (encode g v))
  have edge := p.legal (encode g v)
  simp only [compile,decode_encode,List.mem_map] at edge
  obtain ⟨w, member, eq⟩ := edge
  have accepted : ∃ m ∈ choices, test m := by
    rcases v with ⟨t,mem⟩
    cases t with
    | terminal r =>
      simp [next] at member
      subst w
      refine ⟨.pass, by simp [choices], ?_⟩
      apply beq_iff_eq.mpr
      exact congrArg some eq
    | live c =>
      obtain ⟨m, hm, h⟩ := List.mem_filterMap.mp member
      refine ⟨m, hm, ?_⟩
      change ((step g update (.live c, mem) m).map (encode g) == _) = true
      apply beq_iff_eq.mpr
      rw [h, Option.map_some, eq]
  change (step g update v ((choices.find? test).getD .pass)).map (encode g) = _
  cases h : choices.find? test with
  | none =>
    obtain ⟨m,hm,t⟩ := accepted
    exact (List.find?_eq_none.mp h m hm t).elim
  | some m =>
    have ok : test m := List.find?_some h
    exact beq_iff_eq.mp ok

/-- A physical defender/attacker follows the lifted finite-memory strategy
at live turns belonging to that side. The adversary remains unrestricted. -/
def Obeys (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (who : Bool) (p : Policy (compile g update)) (moves : Nat → Move n) : Prop :=
  ∀ t c acc, follow g update s mem moves t = some (.live c, acc) →
    decide (c.turn = .defense) = who → moves t = policyMove g update p (.live c, acc)

/-- Strategy correspondence for arbitrary opponent plays, including nonperiodic
ones. Thus both graph guarantees transfer back to the physical choice of moves. -/
theorem follows_of_obeys (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (who : Bool) (p : Policy (compile g update)) (moves : Nat → Move n)
    (legal : ContinuingPlay.Legal g s moves) (obeys : Obeys g update s mem who p moves) :
    ∃ x, Path g update s mem x ∧ Follows (compile g update) who p x ∧
      ∀ i, follow g update s mem moves i = some (decode g (x i)) := by
  obtain ⟨x, hx, seen⟩ := path_of_legal g update s mem moves legal
  have canonical (i) : encode g (decode g (x i)) = x i := by
    cases i with
    | zero => rw [hx.1,decode_encode]
    | succ i =>
      obtain ⟨w, _, eq⟩ := List.mem_map.mp (hx.2 i)
      rw [← eq,decode_encode]
  refine ⟨x,hx,?_,seen⟩
  intro i
  refine ⟨hx.2 i,?_⟩
  intro turn
  have st := seen (i+1)
  rw [follow,seen i] at st
  change step g update (decode g (x i)) (moves i) = some (decode g (x (i+1))) at st
  generalize hv : decode g (x i) = v at st
  rcases v with ⟨node,acc⟩
  cases node with
  | terminal r =>
    have atEnd := p.legal (x i)
    simp only [compile,hv,next,List.map_cons,List.map_nil,List.mem_singleton] at atEnd
    have hst := Option.some.inj st
    exact (canonical (i+1)).symm.trans ((congrArg (encode g) hst.symm).trans atEnd.symm)
  | live c =>
    have actual := obeys i c acc ((seen i).trans (congrArg some hv)) (by simpa [compile,hv] using turn)
    rw [actual] at st
    have policy := policyMove_step g update p (.live c,acc)
    rw [st, Option.map_some, canonical (i+1), ← hv,canonical i] at policy
    exact Option.some.inj policy

/-- A match between two lifted policies is physically realizable and has the
same complete vertex trajectory as their game in the finite arena. -/
theorem realize_match (g : Game B n) (update : Monitor B n k) (s : State B n) (mem : Fin k)
    (d a : Policy (compile g update)) :
    let x := matchPath (compile g update) d a (encode g (initial g s mem))
    ∃ moves, ContinuingPlay.Legal g s moves ∧
      Obeys g update s mem true d moves ∧ Obeys g update s mem false a moves ∧
      ∀ i, follow g update s mem moves i = some (decode g (x i)) := by
  let x := matchPath (compile g update) d a (encode g (initial g s mem))
  let active (i : Nat) := if (compile g update).defender (x i) then d else a
  let moves (i : Nat) := policyMove g update (active i) (decode g (x i))
  have isNext (i) : (active i).move (x i) = x (i+1) := by
    dsimp only [x, active, matchPath]
    split <;> rfl
  have canon (i) : encode g (decode g (x i)) = x i := by
    cases i with
    | zero => exact congrArg (encode g) (decode_encode g _)
    | succ i =>
      obtain ⟨w, _, eq⟩ := List.mem_map.mp ((active i).legal (x i))
      rw [← isNext, ← eq, decode_encode]
  have seen (i) : follow g update s mem moves i = some (decode g (x i)) := by
    induction i with
    | zero => simp [follow,x,matchPath]
    | succ i ih =>
      rw [follow,ih]
      have h := policyMove_step g update (active i) (decode g (x i))
      change (step g update (decode g (x i)) (moves i)).map (encode g) = _ at h
      rw [canon, isNext] at h
      cases st : step g update (decode g (x i)) (moves i) with
      | none => simp [st] at h
      | some v =>
        have eq : encode g v = x (i+1) := Option.some.inj (by simpa only [st, Option.map_some] using h)
        simp [st, ← eq]
  refine ⟨moves, ?_, ?_, ?_, seen⟩
  · intro i invalid
    have h := follow_projects g update s mem moves i
    simp [seen i, invalid] at h
  · intro i c acc actual whose
    have eq := Option.some.inj ((seen i).symm.trans actual)
    have defender : (compile g update).defender (x i) = true := by simp [compile,eq,whose]
    simp [moves,active,defender,eq]
  · intro i c acc actual whose
    have eq := Option.some.inj ((seen i).symm.trans actual)
    have attacker : (compile g update).defender (x i) = false := by simp [compile,eq,whose]
    simp [moves,active,attacker,eq]

end Golver.GameModel.GoArena
