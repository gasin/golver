import GoArena
import ResourceBudget

/-! The continuing board game with a finite, non-replenishing outside stock.
The current balance controls only funding. A separate finite memory may read
the action and the balance before payment, including for a dry pass. -/
namespace Golver.GameModel.FundedArena

open ResourceBudget
variable {B : Type} {n k : Nat} [DecidableEq B]

abbrev Vertex (B : Type) (n k : Nat) := GoArena.Vertex B n k × Stock
abbrev Monitor (B : Type) (n k : Nat) :=
  Fin k → Stock → Core B n → PlayableMoves.Action n → Fin k

/-- On a live vertex apply exactly the continuing physical move and its
funding rule. The placement which reaches a terminal must also be funded. -/
def step (g : Game B n) (update : Monitor B n k) (v : Vertex B n k)
    (m : Move n) : Option (Vertex B n k) :=
  match v.1.1 with
  | .terminal _ => some v
  | .live c => do
    let balance ← v.2.charge c.turn (PlayableMoves.tag c m)
    let next ← GoArena.step g (fun mem => update mem v.2) v.1 m
    return (next, balance)

theorem live_step_iff (g : Game B n) (update : Monitor B n k)
    (c : Core B n) (mem : Fin k) (b : Stock) (w : Vertex B n k) (m : Move n) :
    step g update ((.live c, mem), b) m = some w ↔
      b.charge c.turn (PlayableMoves.tag c m) = some w.2 ∧
      GoArena.step g (fun x => update x b) (.live c, mem) m = some w.1 := by
  rcases w with ⟨w,b'⟩
  cases hc : b.charge c.turn (PlayableMoves.tag c m) <;>
    cases hp : GoArena.step g (fun x => update x b) (.live c, mem) m <;>
    simp [step,hc,hp,and_comm]

private theorem step_within {g : Game B n} {update : Monitor B n k}
    {v w : Vertex B n k} {m : Move n} (h : step g update v m = some w) :
    w.2.Within v.2 := by
  rcases v with ⟨⟨node,mem⟩,b⟩
  cases node with
  | terminal r => have e := Option.some.inj h; subst w; exact Stock.Within.refl _
  | live c => exact Stock.charge_within ((live_step_iff ..).mp h).1

theorem pass_available (g : Game B n) (update : Monitor B n k) (v : Vertex B n k) :
    ∃ w, step g update v .pass = some w := by
  rcases v with ⟨⟨node,mem⟩,b⟩
  cases node with
  | terminal r => exact ⟨_,rfl⟩
  | live c =>
    obtain ⟨b',paid⟩ := b.pass_available (n := n) c.turn
    have legal : ∃ w, GoArena.step g (fun x => update x b) (.live c,mem) .pass = some w := by
      cases h : g.terminal c.board <;>
        simp [GoArena.step,Game.advanceContinuing,State.initial,Game.boardAfter,h]
    obtain ⟨w,hw⟩ := legal
    exact ⟨(w,b'), (live_step_iff ..).2 ⟨paid,hw⟩⟩

/-- The stock filter is applied before any successor, including a board ending. -/
def successors (g : Game B n) (update : Monitor B n k) (v : Vertex B n k) :
    List (Vertex B n k) :=
  match v.1.1 with
  | .terminal _ => [v]
  | .live c => (g.legalMoves c).filterMap (step g update v)

theorem edge_iff (g : Game B n) (update : Monitor B n k) (v w : Vertex B n k) :
    w ∈ successors g update v ↔ ∃ m, step g update v m = some w := by
  rcases v with ⟨⟨node,mem⟩,b⟩
  cases node with
  | terminal r =>
    simp only [successors,List.mem_singleton]
    exact ⟨fun e => ⟨.pass,congrArg some e.symm⟩, fun ⟨_,h⟩ => (Option.some.inj h).symm⟩
  | live c =>
    simp only [successors,List.mem_filterMap]
    constructor
    · exact fun ⟨m,_,h⟩ => ⟨m,h⟩
    · rintro ⟨m,h⟩
      refine ⟨m,(g.mem_legalMoves_iff c m).2 ?_,h⟩
      have phys := ((live_step_iff ..).mp h).2
      cases hb : g.boardAfter c m with
      | none => simp [GoArena.step,Game.advanceContinuing,State.initial,hb] at phys
      | some b => rfl

def vertices (g : Game B n) (k : Nat) (cap : Stock) : List (Vertex B n k) :=
  (GoArena.vertices g k).flatMap fun v => cap.states.map (v, ·)

omit [DecidableEq B] in
private theorem mem_vertices (g : Game B n) (cap : Stock) (v : Vertex B n k) :
    v ∈ vertices g k cap ↔ v.2.Within cap := by
  rcases v with ⟨node,b⟩
  simp [vertices,GoArena.covers,Stock.mem_states]

def decode (g : Game B n) (k : Nat) (cap : Stock) (i : Fin (vertices g k cap).length) :
    Vertex B n k := (vertices g k cap)[i]

omit [DecidableEq B] in
private theorem decode_within (g : Game B n) (cap : Stock) (i : Fin (vertices g k cap).length) :
    (decode g k cap i).2.Within cap :=
  (mem_vertices ..).1 (List.getElem_mem ..)

def encode (g : Game B n) (cap : Stock) (v : Vertex B n k) (h : v.2.Within cap) :
    Fin (vertices g k cap).length :=
  ⟨_, List.idxOf_lt_length_iff.mpr ((mem_vertices g cap v).2 h)⟩

@[simp] theorem decode_encode (g : Game B n) (cap : Stock) (v : Vertex B n k)
    (h : v.2.Within cap) : decode g k cap (encode g cap v h) = v := List.getElem_idxOf ..

def start (g : Game B n) (cap : Stock) (s : State B n) (mem : Fin k) :=
  encode g cap (GoArena.initial g s mem,cap) (Stock.Within.refl _)

@[simp] theorem decode_start (g : Game B n) (cap : Stock) (s : State B n) (mem : Fin k) :
    decode g k cap (start g cap s mem) = (GoArena.initial g s mem,cap) := decode_encode ..

private def edges (g : Game B n) (cap : Stock) (update : Monitor B n k)
    (i : Fin (vertices g k cap).length) : List (Fin (vertices g k cap).length) :=
  (successors g update (decode g k cap i)).attach.map fun w =>
    encode g cap w.val (by
      obtain ⟨m,h⟩ := (edge_iff ..).1 w.property
      exact (step_within h).trans (decode_within ..))

private theorem encoded_move (g : Game B n) (cap : Stock) (update : Monitor B n k)
    (i : Fin (vertices g k cap).length) {m : Move n} {w : Vertex B n k}
    (h : step g update (decode g k cap i) m = some w) :
    encode g cap w ((step_within h).trans (decode_within ..)) ∈ edges g cap update i := by
  have hw := (edge_iff ..).2 ⟨m,h⟩
  let t : {x // x ∈ successors g update (decode g k cap i)} := ⟨w,hw⟩
  exact List.mem_map.mpr ⟨t,List.mem_attach ..,rfl⟩

def compile (g : Game B n) (cap : Stock) (update : Monitor B n k) :
    Golver.OmegaGame.Arena (vertices g k cap).length where
  defender i := match (decode g k cap i).1.1 with
    | .terminal _ => false
    | .live c => decide (c.turn = .defense)
  next := edges g cap update
  live i := by
    obtain ⟨w,hw⟩ := pass_available g update (decode g k cap i)
    exact List.ne_nil_of_mem (encoded_move g cap update i hw)

/-- Every outgoing edge has an actual legal funded move, and every legal
funded move is represented. Enumeration aliases may denote the same vertex. -/
theorem moves_exactly (g : Game B n) (cap : Stock) (update : Monitor B n k)
    (i : Fin (vertices g k cap).length) (w : Vertex B n k) :
    (∃ j ∈ (compile g cap update).next i, decode g k cap j = w) ↔
      ∃ m, step g update (decode g k cap i) m = some w := by
  constructor
  · rintro ⟨j,hj,rfl⟩
    obtain ⟨v,_,rfl⟩ := List.mem_map.mp hj
    rw [decode_encode]
    exact (edge_iff ..).1 v.property
  · rintro ⟨m,h⟩
    exact ⟨_,encoded_move g cap update i h,decode_encode ..⟩

/-- Complete move streams and graph paths have the same observations at
every turn, including nonperiodic play and the final absorbing node. -/
theorem paths_exactly (g : Game B n) (cap : Stock) (update : Monitor B n k)
    (s : State B n) (mem : Fin k) (v : Nat → Vertex B n k)
    (root : v 0 = (GoArena.initial g s mem,cap)) :
    (∃ moves : Nat → Move n, ∀ t, step g update (v t) (moves t) = some (v (t+1))) ↔
    ∃ path : Nat → Fin (vertices g k cap).length, path 0 = start g cap s mem ∧
      (∀ t, path (t+1) ∈ (compile g cap update).next (path t)) ∧
      ∀ t, decode g k cap (path t) = v t := by
  constructor
  · rintro ⟨moves,legal⟩
    have within (t : Nat) : (v t).2.Within cap := by
      induction t with
      | zero => simp only [root]; exact Stock.Within.refl _
      | succ t ih => exact (step_within (legal t)).trans ih
    let path t := encode g cap (v t) (within t)
    refine ⟨path, ?_, ?_, fun _ => decode_encode ..⟩
    · simp [path,root,start]
    · intro t
      have h : step g update (decode g k cap (path t)) (moves t) = some (v (t+1)) := by
        simpa [path] using legal t
      exact encoded_move g cap update (path t) h
  · rintro ⟨path,_,legal,seen⟩
    have move (t : Nat) : ∃ m, step g update (v t) m = some (v (t+1)) := by
      rw [← seen t]
      exact (moves_exactly ..).1 ⟨_,legal t,seen (t+1)⟩
    exact ⟨fun t => (move t).choose,fun t => (move t).choose_spec⟩

private def ignore : GoArena.Monitor B n 1 := fun _ _ _ => 0

private theorem forget_step {g : Game B n} {update : Monitor B n k} {v w : Vertex B n k}
    {m : Move n} (h : step g update v m = some w) :
    GoArena.step g ignore (v.1.1,0) m = some (w.1.1,0) := by
  rcases v with ⟨⟨node,mem⟩,b⟩
  cases node with
  | terminal r => have e := Option.some.inj h; subst w; rfl
  | live c =>
    obtain ⟨_,phys⟩ := (live_step_iff ..).mp h
    cases advance : g.advanceContinuing (State.initial c) m with
    | none => simp [GoArena.step,advance] at phys
    | some a =>
      simp only [GoArena.step,advance,Option.map_some,Option.some.injEq] at phys
      simp [GoArena.step,advance,← phys,ignore]

/-- Forgetting stock and finite memory gives the actual continuing board
run with the same given moves, including any physical history in the input.
At a terminal the later entries of the move stream are ignored. -/
theorem physical_projection (g : Game B n) (update : Monitor B n k) (s : State B n)
    (cap : Stock) (mem : Fin k) (v : Nat → Vertex B n k) (moves : Nat → Move n)
    (root : v 0 = (GoArena.initial g s mem,cap))
    (funded : ∀ t, step g update (v t) (moves t) = some (v (t+1))) :
    ∀ t, (ContinuingPlay.run g s moves t).map GoArena.observe = some (v t).1.1 := by
  intro t
  have board : GoArena.follow g ignore s 0 moves t = some ((v t).1.1,0) := by
    induction t with
    | zero => simp [GoArena.follow,root,GoArena.initial]
    | succ t ih => simpa only [GoArena.follow,ih,Option.bind_some] using forget_step (funded t)
  rw [← GoArena.follow_projects g ignore s 0 moves t,board]
  rfl

theorem terminal_next (g : Game B n) (cap : Stock) (update : Monitor B n k)
    (i : Fin (vertices g k cap).length) (r : BoardResult)
    (h : (decode g k cap i).1.1 = .terminal r) :
    ∀ j ∈ (compile g cap update).next i, (decode g k cap j).1.1 = .terminal r := by
  intro j hj
  obtain ⟨m,hm⟩ := (moves_exactly g cap update i _).1 ⟨j,hj,rfl⟩
  simp only [step,h,Option.some.injEq] at hm
  exact hm ▸ h

end Golver.GameModel.FundedArena
