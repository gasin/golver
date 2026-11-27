import GuardedArena
import FundedValue

/-! A physical certificate for forced death at every finite endowment. The
attacker has an always-affordable move; the defender may reset a local rank
only by paying a ko threat. Both players' passes remain available. -/
namespace Golver.GameModel.GuardedDepletion

open Golver OmegaGame ResourceBudget PlayableMoves
variable {B : Type} {n k z : Nat} [DecidableEq B] {g : Game B n}

/-- Such an attack move can be played even when every outside stock is zero. -/
def AlwaysFunded : Action n → Prop
  | .withThreat _ => False
  | _ => True

/-- Every permitted continuation either reaches Dead, decreases the rank,
or buys a further attempt by spending a defending ko threat. -/
def Progress (region : Core B n → Prop) (rank : Core B n → Nat)
    (c : Core B n) (a : Action n) : GoArena.Node B n → Prop
  | .terminal r => r = .dead
  | .live d => region d ∧ (rank d < rank c ∨ c.turn = .defense ∧ ∃ p, a = .withThreat p)

/-- The premises refer only to the physical board graph and action tags.
A certificate can cover cycles, including those allowing arbitrarily many
laps as the initial stock varies. -/
structure DeadCertificate (g : Game B n) where
  region : Core B n → Prop
  rank : Core B n → Nat
  attack : ∀ c, region c → c.turn = .attack →
    ∃ m dest, GuardedArena.physical g (.live c) m = some (.move c (tag c m) dest) ∧
      AlwaysFunded (tag c m) ∧ Progress region rank c (tag c m) dest
  defense : ∀ c, region c → c.turn = .defense → ∀ m dest,
    GuardedArena.physical g (.live c) m = some (.move c (tag c m) dest) →
      Progress region rank c (tag c m) dest

private def coreRank (rank : Core B n → Nat) : GoArena.Node B n → Nat
  | .terminal _ => 0
  | .live c => rank c

private def Inside (cert : DeadCertificate g) (v : FundedArena.Vertex B n k) : Prop :=
  ∃ c, v.1.1 = .live c ∧ cert.region c

private def Advances (cert : DeadCertificate g) (v w : FundedArena.Vertex B n k) : Prop :=
  w.1.1 = .terminal .dead ∨ Inside cert w ∧ w.2.defenseThreat ≤ v.2.defenseThreat ∧
    (w.2.defenseThreat < v.2.defenseThreat ∨ coreRank cert.rank w.1.1 < coreRank cert.rank v.1.1)

private theorem payable {a : Action n} (b : Stock) (s : Side) (h : AlwaysFunded a) :
    ∃ b', b.charge s a = some b' := by
  cases a with
  | pass => exact b.pass_available s
  | ordinary _ => exact ⟨_, rfl⟩
  | withThreat _ => exact h.elim

private theorem advances_of_progress (cert : DeadCertificate g) {c : Core B n}
    {a : Action n} {dest : GoArena.Node B n} {b b' : Stock} (mem nextMem : Fin k)
    (h : Progress cert.region cert.rank c a dest) (paid : b.charge c.turn a = some b') :
    Advances cert ((.live c,mem),b) ((dest,nextMem),b') := by
  cases dest with
  | terminal r => exact Or.inl (congrArg GoArena.Node.terminal h)
  | live d =>
    obtain ⟨reg, smaller | ⟨defender,p,rfl⟩⟩ := h
    · exact Or.inr ⟨⟨d,rfl,reg⟩,(Stock.charge_within paid).2.2.1,Or.inr smaller⟩
    · refine Or.inr ⟨⟨d,rfl,reg⟩, (Stock.charge_within paid).2.2.1, Or.inl ?_⟩
      simp only [defender, Stock.charge] at paid
      split at paid
      · contradiction
      · cases paid
        simp
        omega

private theorem force_advances (cert : DeadCertificate g) (cap : Stock)
    (update : FundedArena.Monitor B n k) (i : Fin (FundedArena.vertices g k cap).length)
    (inside : Inside cert (FundedArena.decode g k cap i)) :
    CanForce (FundedArena.compile g cap update) false i
      (fun j => Advances cert (FundedArena.decode g k cap i) (FundedArena.decode g k cap j)) := by
  obtain ⟨c,hc,reg⟩ := inside
  let v := FundedArena.decode g k cap i
  have hv : v = ((.live c, v.1.2),v.2) := congrArg (fun node => ((node,v.1.2),v.2)) hc
  cases turn : c.turn with
  | attack =>
    obtain ⟨m,dest,physical,funded,good⟩ := cert.attack c reg turn
    obtain ⟨b',paid⟩ := payable v.2 c.turn funded
    let w : FundedArena.Vertex B n k := ((dest,update v.1.2 v.2 c (tag c m)),b')
    have st : FundedArena.step g update v m = some w := by
      rw [← GuardedArena.step_eq]
      simp only [show v.1.1 = .live c from hc,physical,Option.bind_some,GuardedArena.applyEdge,paid]
      rfl
    obtain ⟨j,edge,seen⟩ := (FundedArena.moves_exactly g cap update i w).2 ⟨m,st⟩
    simp only [CanForce,FundedArena.compile,hc,turn,reduceCtorEq,decide_false,↓reduceIte]
    refine ⟨j,edge,?_⟩
    change Advances cert v _
    rw [seen]
    exact hv ▸ advances_of_progress cert v.1.2 _ good paid
  | defense =>
    simp only [CanForce,FundedArena.compile,hc,turn,decide_true,reduceCtorEq,↓reduceIte]
    intro j edge
    let w := FundedArena.decode g k cap j
    obtain ⟨m,st⟩ := (FundedArena.moves_exactly g cap update i w).1 ⟨j,edge,rfl⟩
    have st' : FundedArena.step g update ((.live c,v.1.2),v.2) m = some w := hv ▸ st
    obtain ⟨paid,physical⟩ := (FundedArena.live_step_iff ..).1 st'
    cases actual : g.advanceContinuing (State.initial c) m with
    | none => simp [GoArena.step,actual] at physical
    | some result =>
      have dest : GoArena.observe result = w.1.1 := congrArg Prod.fst
        (Option.some.inj (by simpa [GoArena.step,actual] using physical :
          some (GoArena.observe result, update v.1.2 v.2 c (tag c m)) = some w.1))
      have hp : GuardedArena.physical g (.live c) m = some (.move c (tag c m) w.1.1) := by
        simp [GuardedArena.physical,actual,dest]
      change Advances cert v w
      rw [hv]
      exact advances_of_progress cert _ w.1.2 (cert.defense c reg turn m _ hp) paid

/-- The natural-number pair (remaining defender threats, physical rank)
cannot strictly decrease forever. -/
private theorem lex_descent_impossible (stock rank : Nat → Nat)
    (step : ∀ t, stock (t+1) ≤ stock t ∧ (stock (t+1) < stock t ∨ rank (t+1) < rank t)) : False := by
  obtain ⟨cut,stable⟩ := OmegaStrategy.eventually_never_of_descends
    (fun t => stock (t+1) < stock t) stock (fun t => (step t).1) (fun _ h => h)
  obtain ⟨_,_,bad⟩ := OmegaStrategy.infinitely_often_of_descends (fun _ => False)
    (fun t => rank (cut+t)) (fun t _ => ((step (cut+t)).2.resolve_left (stable _ (by omega)))) 0
  exact bad

/-- The attacker has a positional policy forcing an actual Dead terminal
against every legal, potentially history-dependent defender. -/
theorem forces_dead (cert : DeadCertificate g) (stock : Stock) (update : FundedArena.Monitor B n k)
    (s : State B n) (mem : Fin k) (live : g.terminal s.core.board = none) (reg : cert.region s.core) :
    let arena := FundedArena.compile g stock update
    let initial := FundedArena.start g stock s mem
    ∃ p : Policy arena, ∀ x, x 0 = initial → Follows arena false p x →
      ∃ t, (FundedArena.decode g k stock (x t)).1.1 = .terminal .dead := by
  let dec := FundedArena.decode g k stock
  obtain ⟨p,policy⟩ := pick_policy (g := FundedArena.compile g stock update) false
    (fun i => Inside cert (dec i)) (fun i j => Advances cert (dec i) (dec j))
    (force_advances cert stock update)
  refine ⟨p,?_⟩
  intro x root follows
  apply Classical.byContradiction
  intro no
  have noDead (t) : (dec (x t)).1.1 ≠ .terminal .dead := fun hit => no ⟨t,hit⟩
  have stays (t : Nat) : Inside cert (dec (x t)) := by
    induction t with
    | zero => exact ⟨s.core, by simp [dec,root,GoArena.initial,live], reg⟩
    | succ t ih => exact ((policy x follows t ih).resolve_left (noDead (t+1))).1
  exact lex_descent_impossible (fun t => (dec (x t)).2.defenseThreat)
    (fun t => coreRank cert.rank (dec (x t)).1.1)
    (fun t => ((policy x follows t (stays t)).resolve_left (noDead (t+1))).2)

/-- One physical certificate proves Dead for all finite stocks and every
live scoring rule, including at the empty stock. -/
theorem solve_dead (cert : DeadCertificate g) (stock : Stock) (update : FundedArena.Monitor B n k)
    (classify : FundedValue.Grades B n k z) (s : State B n) (mem : Fin k)
    (live : g.terminal s.core.board = none) (reg : cert.region s.core) :
    FundedValue.solve g update classify s mem stock = 0 := by
  obtain ⟨a,force⟩ := forces_dead cert stock update s mem live reg
  obtain ⟨d,lower⟩ := (FundedValue.solve_isValue g update classify s mem stock).1
  let arena := FundedArena.compile g stock update
  let x := matchPath arena d a (FundedArena.start g stock s mem)
  obtain ⟨defense,attack⟩ := match_both arena d a (FundedArena.start g stock s mem)
  obtain ⟨t,dead⟩ := force x rfl attack
  have eq := FundedValue.score_of_terminal g update classify stock x (fun i => (attack i).1) t .dead dead
  have bound := lower x rfl defense
  change FundedValue.solve g update classify s mem stock ≤
    OmegaOutcome.grade (fun i => FundedValue.label classify (FundedArena.decode g k stock (x i))) at bound
  rw [eq] at bound
  exact Fin.le_antisymm bound (Nat.zero_le _)

/-! A synthetic move graph with two ko traps. At the hub at least one trap
is open to attack. Defending a trap requires a paid recapture or a pass that
allows immediate capture. The certificate checks all listed physical moves. -/
namespace AlternatingKo

inductive Board where
  | hub | left | right | captured
  deriving DecidableEq, Repr

def game : Game Board 2 where
  boards := [.hub,.left,.right,.captured]
  covers b := by cases b <;> simp
  terminal b := if b = .captured then some .dead else none
  place b s p := match b, s with
    | .hub, .attack => some (if p = 0 then .left else .right)
    | .left, .defense | .right, .defense => if p = 0 then some .hub else none
    | .left, .attack | .right, .attack => if p = 0 then some .captured else none
    | _, _ => none

def core (b : Board) (turn : Side) (ban : Option (Fin 2)) : Core Board 2 :=
  ⟨b,turn,Vector.ofFn (fun p => decide (ban = some p))⟩

private def region : List (Core Board 2) :=
  [core .hub .attack none, core .hub .attack (some 0), core .hub .attack (some 1),
   core .left .defense (some 0), core .right .defense (some 0),
   core .left .attack none, core .right .attack none]

private def rank (c : Core Board 2) : Nat :=
  if c.board = .hub then 2 else if c.turn = .defense then 1 else 0

private def moves : List (Move 2) := .pass :: (List.finRange 2).map Move.play
private def nodes : List (GoArena.Node Board 2) := (GoArena.vertices game 1).map Prod.fst

private instance (a : Action 2) : Decidable (AlwaysFunded a) := by cases a <;> unfold AlwaysFunded <;> infer_instance
private instance (c : Core Board 2) (a : Action 2) (d : GoArena.Node Board 2) :
    Decidable (Progress (· ∈ region) rank c a d) := by cases d <;> unfold Progress <;> infer_instance

private def cert : DeadCertificate game where
  region c := c ∈ region
  rank := rank
  attack c reg turn := by
    have checked : ∀ c ∈ region, c.turn = .attack → ∃ m ∈ moves, ∃ d ∈ nodes,
      GuardedArena.physical game (.live c) m = some (.move c (tag c m) d) ∧
      AlwaysFunded (tag c m) ∧ Progress (· ∈ region) rank c (tag c m) d := by decide +kernel
    obtain ⟨m,_,d,_,ok⟩ := checked c reg turn
    exact ⟨m,d,ok⟩
  defense c reg turn m d h := by
    have checked : ∀ c ∈ region, c.turn = .defense → ∀ m ∈ moves, ∀ d ∈ nodes,
      GuardedArena.physical game (.live c) m = some (.move c (tag c m) d) →
      Progress (· ∈ region) rank c (tag c m) d := by decide +kernel
    have hm : m ∈ moves := by cases m <;> simp [moves]
    have hd : d ∈ nodes := List.mem_map.mpr ⟨(d,0),GoArena.covers game (k := 1) (d,0),rfl⟩
    exact checked c reg turn m hm d hd h

/-- Attacking at the other open point alternates the two physical ko traps.
Each return to the hub costs the defender one threat. -/
theorem two_recaptures (remaining : Nat) :
    let atHub := fun threat : Nat =>
      (((GoArena.Node.live (core .hub .attack (some 0)),0),⟨0,0,threat,0⟩) :
        FundedArena.Vertex Board 2 1)
    let steps : List (Move 2) := [.play 1,.play 0,.play 0,.play 0]
    steps.foldlM (FundedArena.step game (fun _ _ _ _ => 0)) (atHub (remaining+2)) =
      some (atHub remaining) := by rfl

/-- From the initial hub position the attacker can force death for every
finite endowment, including every finite number of funded recaptures. -/
theorem alternating_recapture_dead {k z : Nat} (stock : ResourceBudget.Stock)
    (update : FundedArena.Monitor Board 2 k) (classify : FundedValue.Grades Board 2 k z) (mem : Fin k) :
    FundedValue.solve game update classify (State.initial (core .hub .attack none)) mem stock = 0 :=
  solve_dead cert stock update classify _ mem rfl (by change core .hub .attack none ∈ region; decide +kernel)

end AlternatingKo
end Golver.GameModel.GuardedDepletion
