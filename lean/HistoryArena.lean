import ContinuingPlay
import InfiniteBuchi

/-! The arena of full physical histories. Absorbing board results permit one
infinite-path semantics for finite and infinite plays. No return stops a game,
and the original runner supplies legal moves, ko charges, and chronologies. -/
namespace Golver.GameModel.HistoryArena

variable {B : Type} {n : Nat} [DecidableEq B]
abbrev Node (B : Type) (n : Nat) := AdvanceResult B n

def initial (g : Game B n) (s : State B n) : Node B n :=
  match g.terminal s.core.board with
  | some r => .done r
  | none => .next s

def step (g : Game B n) : Node B n → Move n → Option (Node B n)
  | .done r, _ => some (.done r)
  | .next s, m => g.advanceContinuing s m

def successors (g : Game B n) : Node B n → List (Node B n)
  | .done r => [.done r]
  | .next s => (g.legalMoves s.core).filterMap (g.advanceContinuing s)

/-- Each arena edge can be played physically, and every legal move produces
an arena edge. Different moves to the same board terminal have the same value. -/
theorem edge_iff (g : Game B n) (u v : Node B n) :
    v ∈ successors g u ↔ ∃ m, step g u m = some v := by
  cases u with
  | done r =>
    simp [successors,step,eq_comm]
    exact ⟨fun h => ⟨.pass,h⟩,fun ⟨_,h⟩ => h⟩
  | next s =>
    simp only [successors,List.mem_filterMap,step]
    constructor
    · rintro ⟨m,_,h⟩; exact ⟨m,h⟩
    · rintro ⟨m,h⟩
      refine ⟨m,(g.mem_legalMoves_iff s.core m).2 ?_,h⟩
      cases b : g.boardAfter s.core m with
      | none => simp [Game.advanceContinuing,b] at h
      | some _ => rfl

def arena (g : Game B n) : BuchiReach.Arena (Node B n) where
  owner u := match u with
    | .done _ => .defense
    | .next s => s.core.turn
  next := successors g
  live u := by
    have pass : ∃ v, step g u .pass = some v := by
      cases u with
      | done r => exact ⟨_,rfl⟩
      | next s =>
        cases t : g.terminal s.core.board <;> simp [step,Game.advanceContinuing,Game.boardAfter,t]
    obtain ⟨v,hv⟩ := pass
    exact List.ne_nil_of_mem ((edge_iff g _ _).2 ⟨.pass,hv⟩)

def Path (g : Game B n) (s : State B n) (run : Nat → Node B n) : Prop :=
  run 0 = initial g s ∧ ∀ i, run (i+1) ∈ (arena g).next (run i)

private theorem advance_run (g : Game B n) (s : State B n) (moves : Nat → Move n) (i : Nat) :
    ContinuingPlay.run g s moves (i+1) =
      (ContinuingPlay.run g s moves i).bind (fun u => step g u (moves i)) := by
  cases h : ContinuingPlay.run g s moves i with
  | none => simp [ContinuingPlay.run,h]
  | some u => cases u <;> simp [ContinuingPlay.run,h,step]

/-- An arbitrary legal physical move stream lifts, retaining every live state
including resource balances and the entire chronological play to that time. -/
theorem path_of_legal (g : Game B n) (s : State B n) (moves : Nat → Move n)
    (legal : ContinuingPlay.Legal g s moves) :
    ∃ run, Path g s run ∧ ∀ i, ContinuingPlay.run g s moves i = some (run i) := by
  have existsAt (i) : ∃ u, ContinuingPlay.run g s moves i = some u := by
    cases h : ContinuingPlay.run g s moves i with
    | none => exact (legal i h).elim
    | some u => exact ⟨_,rfl⟩
  let run i := (existsAt i).choose
  have seen (i) : ContinuingPlay.run g s moves i = some (run i) := (existsAt i).choose_spec
  refine ⟨run,⟨?_,?_⟩,seen⟩
  · exact (Option.some.inj (seen 0)).symm
  · intro i
    apply (edge_iff g _ _).2
    refine ⟨moves i,?_⟩
    have h := seen (i+1)
    simpa only [advance_run,seen i,Option.bind_some] using h

private theorem realize (g : Game B n) (s : State B n) (moves : Nat → Move n)
    (run : Nat → Node B n) (root : run 0 = initial g s)
    (chosen : ∀ i, step g (run i) (moves i) = some (run (i+1))) :
    ContinuingPlay.Legal g s moves ∧ ∀ i, ContinuingPlay.run g s moves i = some (run i) := by
  have seen (i) : ContinuingPlay.run g s moves i = some (run i) := by
    induction i with
    | zero => rw [root]; rfl
    | succ i ih => simpa only [advance_run,ih,Option.bind_some] using chosen i
  exact ⟨fun i => by simp [seen i],seen⟩

/-- Conversely, every path of the arena is realized by a legal Go move stream. -/
theorem legal_of_path (g : Game B n) (s : State B n) (run : Nat → Node B n)
    (path : Path g s run) :
    ∃ moves, ContinuingPlay.Legal g s moves ∧ ∀ i, ContinuingPlay.run g s moves i = some (run i) := by
  let moves i := ((edge_iff g _ _).1 (path.2 i)).choose
  have chosen (i) : step g (run i) (moves i) = some (run (i+1)) :=
    ((edge_iff g _ _).1 (path.2 i)).choose_spec
  exact ⟨moves,realize g s moves run path.1 chosen⟩

/-- Pick a physical move implementing the chosen successor for the current
machine memory. Several legal moves may reach the same terminal. Any one of them
implements that terminal edge. -/
noncomputable def machineMove (g : Game B n) (p : InfiniteBuchi.Machine (arena g))
    (mem : p.Mem) (u : Node B n) : Move n :=
  ((edge_iff g _ _).1 (p.legal mem u)).choose

theorem machineMove_spec (g : Game B n) (p : InfiniteBuchi.Machine (arena g))
    (mem : p.Mem) (u : Node B n) :
    step g u (machineMove g p mem u) = some (p.pick mem u) :=
  ((edge_iff g _ _).1 (p.legal mem u)).choose_spec

/-- The private memory at turn i depends only on the successive vertices that
have actually been reached through turn i. The opponent's choices stay free. -/
def MachineObeys (g : Game B n) (side : Side) (p : InfiniteBuchi.Machine (arena g))
    (moves : Nat → Move n) (run : Nat → Node B n) : Prop :=
  ∀ i, (arena g).owner (run i) = side →
    moves i = machineMove g p (InfiniteBuchi.memory p run i) (run i)

/-- The opponent may change its continuation after every visit. -/
private theorem machine_obeys_of_moves (g : Game B n) (s : State B n) (moves : Nat → Move n)
    (side : Side) (p : InfiniteBuchi.Machine (arena g)) (run : Nat → Node B n)
    (path : Path g s run) (seen : ∀ i, ContinuingPlay.run g s moves i = some (run i))
    (obeys : MachineObeys g side p moves run) :
    InfiniteBuchi.Obeys (arena g) side p run := by
  intro i
  refine ⟨path.2 i,fun mine => ?_⟩
  have h := seen (i+1)
  rw [advance_run,seen i,Option.bind_some,obeys i mine,machineMove_spec] at h
  exact (Option.some.inj h).symm

/-- A machine-following arena path lifts to the chosen physical moves.
At other turns pick a physical realization of the opponent's observed edge. -/
theorem legal_of_machine (g : Game B n) (s : State B n) (side : Side)
    (p : InfiniteBuchi.Machine (arena g)) (run : Nat → Node B n) (root : run 0 = initial g s)
    (follows : InfiniteBuchi.Obeys (arena g) side p run) :
    ∃ moves, ContinuingPlay.Legal g s moves ∧ MachineObeys g side p moves run ∧
      ∀ i, ContinuingPlay.run g s moves i = some (run i) := by
  let moves i := if (arena g).owner (run i) = side then machineMove g p (InfiniteBuchi.memory p run i) (run i)
    else ((edge_iff g _ _).1 (follows i).1).choose
  have chosen (i) : step g (run i) (moves i) = some (run (i+1)) := by
    by_cases mine : (arena g).owner (run i) = side
    · simpa [moves,mine,(follows i).2 mine] using machineMove_spec g p (InfiniteBuchi.memory p run i) (run i)
    · simpa only [moves,ite_eq_right mine] using ((edge_iff g _ _).1 (follows i).1).choose_spec
  obtain ⟨legal,seen⟩ := realize g s moves run root chosen
  exact ⟨moves,legal,fun i mine => by simp [moves,mine],seen⟩

/-- The same machine guarantees an arbitrary objective on physical trajectories
iff it guarantees that objective on the entire history arena. -/
theorem machine_guarantee_iff (g : Game B n) (s : State B n) (side : Side)
    (p : InfiniteBuchi.Machine (arena g)) (objective : (Nat → Node B n) → Prop) :
    (∀ run, run 0 = initial g s → InfiniteBuchi.Obeys (arena g) side p run → objective run) ↔
    (∀ moves, ContinuingPlay.Legal g s moves → ∀ run,
      (∀ i, ContinuingPlay.run g s moves i = some (run i)) → MachineObeys g side p moves run →
      objective run) := by
  constructor
  · intro arenaGuarantee moves legal run seen obeys
    obtain ⟨x,path,seenX⟩ := path_of_legal g s moves legal
    have same : x = run := funext (fun i => Option.some.inj ((seenX i).symm.trans (seen i)))
    subst x
    exact arenaGuarantee run path.1 (machine_obeys_of_moves g s moves side p run path seen obeys)
  · intro physical run root follow
    obtain ⟨moves,legal,obeys,seen⟩ := legal_of_machine g s side p run root follow
    exact physical moves legal run seen obeys

/-- Two opposing controllers have a common play of real moves. Both private
memories are computed along this same trajectory. -/
theorem machine_match_exists (g : Game B n) (s : State B n) (d a : InfiniteBuchi.Machine (arena g)) :
    ∃ (moves : Nat → Move n) (run : Nat → Node B n), ContinuingPlay.Legal g s moves ∧
      MachineObeys g .defense d moves run ∧ MachineObeys g .attack a moves run ∧
      ∀ i, ContinuingPlay.run g s moves i = some (run i) := by
  obtain ⟨run,root,defends,attacks⟩ := InfiniteBuchi.matched (arena g) d a (initial g s)
  let moves i := match (arena g).owner (run i) with
    | .defense => machineMove g d (InfiniteBuchi.memory d run i) (run i)
    | .attack => machineMove g a (InfiniteBuchi.memory a run i) (run i)
  have chosen (i) : step g (run i) (moves i) = some (run (i+1)) := by
    cases mine : (arena g).owner (run i) with
    | defense => simpa [moves,mine,(defends i).2 mine] using machineMove_spec g d (InfiniteBuchi.memory d run i) (run i)
    | attack => simpa [moves,mine,(attacks i).2 mine] using machineMove_spec g a (InfiniteBuchi.memory a run i) (run i)
  obtain ⟨legal,seen⟩ := realize g s moves run root chosen
  exact ⟨moves,run,legal,fun i h => by simp [moves,h],fun i h => by simp [moves,h],seen⟩

end Golver.GameModel.HistoryArena
