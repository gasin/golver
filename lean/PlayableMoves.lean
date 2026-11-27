import PhysicalPlay

/-! The three observable actions on an open board. The existing physical game
chooses the point; the ko ban at that turn uniquely determines its threat cost. -/
namespace Golver.GameModel.PlayableMoves

variable {B : Type} {n : Nat}

inductive Action (n : Nat) where
  | pass
  | ordinary (point : Fin n)
  | withThreat (point : Fin n)
  deriving DecidableEq, Repr

def Action.move : Action n → Move n
  | .pass => .pass
  | .ordinary p | .withThreat p => .play p

def tag (c : Core B n) : Move n → Action n
  | .pass => .pass
  | .play p => if c.koBan.get p then .withThreat p else .ordinary p

def Allowed (g : Game B n) (c : Core B n) : Action n → Prop
  | .pass => True
  | .ordinary p => (g.place c.board c.turn p).isSome ∧ c.koBan.get p = false
  | .withThreat p => (g.place c.board c.turn p).isSome ∧ c.koBan.get p = true

@[simp] theorem move_of_tag (c : Core B n) (m : Move n) : (tag c m).move = m := by
  cases m with
  | pass => rfl
  | play p => cases h : c.koBan.get p <;> simp [tag, h, Action.move]

theorem allowed_iff (g : Game B n) (c : Core B n) (a : Action n) :
    Allowed g c a ↔ a.move ∈ g.legalMoves c ∧ tag c a.move = a := by
  rw [Game.mem_legalMoves_iff]
  cases a with
  | pass => simp [Allowed, Action.move, Game.boardAfter, tag]
  | ordinary p | withThreat p =>
    cases h : c.koBan.get p <;> simp [Allowed, Action.move, Game.boardAfter, tag, h]

/-- Each legal physical move has exactly one admissible tagged representation. -/
theorem unique_legal_tag (g : Game B n) (c : Core B n) (m : Move n) :
    m ∈ g.legalMoves c ↔ ∃ a, Allowed g c a ∧ a.move = m ∧
      ∀ b, Allowed g c b → b.move = m → b = a := by
  constructor
  · intro hm
    refine ⟨tag c m, (allowed_iff ..).2 (by simp [hm]), move_of_tag .., ?_⟩
    intro b hb hmove
    simpa [hmove] using ((allowed_iff ..).1 hb).2.symm
  · rintro ⟨a, ha, rfl, _⟩
    exact ((allowed_iff ..).1 ha).1

def Action.cost (s : Side) : Action n → Resources
  | .pass => ⟨s.defenderSign, 0⟩
  | .ordinary _ => .zero
  | .withThreat _ => ⟨0, -s.defenderSign⟩

theorem cost_of_tag (c : Core B n) (m : Move n) :
    (tag c m).cost c.turn = c.resourceChange m := by
  cases m with
  | pass => cases ht : c.turn <;> simp [Action.cost, Core.resourceChange, tag, ht, Side.defenderSign]
  | play p =>
    cases ht : c.turn <;> cases hb : c.koBan.get p <;>
      simp [tag, hb, ht, Core.resourceChange, Action.cost, Side.defenderSign]

theorem cost_of_allowed (g : Game B n) (c : Core B n) (a : Action n) (legal : Allowed g c a) :
    a.cost c.turn = c.resourceChange a.move := by
  simpa only [((allowed_iff g c a).1 legal).2] using cost_of_tag c a.move

open PhysicalPlay

variable [DecidableEq B]

private theorem inspect_ok (g : Game B n) (s : State B n) : inspect g s ≠ .illegal := by
  cases b : g.terminal s.core.board <;> cases r : mixedEntry s <;> simp [inspect, b, r]

/-- The physical runner accepts exactly the legal moves on a live frame. -/
theorem live_step_iff (g : Game B n) (s : State B n) (m : Move n) :
    step g m (.live s) ≠ .illegal ↔ m ∈ g.legalMoves s.core := by
  rw [Game.mem_legalMoves_iff]
  cases board : g.boardAfter s.core m with
  | none => simp [step, Game.advanceContinuing, board]
  | some b =>
    cases terminal : g.terminal b <;> simp [step, Game.advanceContinuing, board, terminal, inspect_ok]

/-- After a finite ending the stream is ignored. While live, each supplied
action must have the correct ordinary/with-threat tag. -/
def LegalActions (g : Game B n) (s : State B n) (actions : Nat → Action n) : Prop :=
  Legal g s (fun k => (actions k).move) ∧
    ∀ k t, run g s (fun j => (actions j).move) k = .live t → Allowed g t.core (actions k)

/-- Annotating never removes a physical path. Each observed turn has the
unique admissible tag and erasing all tags recovers the original stream. -/
theorem legal_action_representation (g : Game B n) (s : State B n) (moves : Nat → Move n)
    (legal : Legal g s moves) :
    ∃ actions, LegalActions g s actions ∧ (fun k => (actions k).move) = moves := by
  let actions (k : Nat) := match run g s moves k with
    | .live t => tag t.core (moves k)
    | _ => tag s.core (moves k)
  have erase : (fun k => (actions k).move) = moves := by
    funext k
    simp only [actions]
    split <;> exact move_of_tag ..
  refine ⟨actions, ⟨erase ▸ legal, ?_⟩, erase⟩
  intro k t live
  rw [erase] at live
  have next := legal (k+1)
  rw [run, live] at next
  have allowed := (live_step_iff g t (moves k)).mp next
  simpa only [actions, live] using (allowed_iff g t.core (tag t.core (moves k))).2 (by simp [allowed])

/-- Preserve every chosen move before the cutoff, then always pass. -/
def passAfter (moves : Nat → Move n) (cut : Nat) (k : Nat) : Move n :=
  if k < cut then moves k else .pass

theorem passAfter_agrees (g : Game B n) (s : State B n) (moves : Nat → Move n) (cut k : Nat)
    (before : k ≤ cut) :
    run g s (passAfter moves cut) k = run g s moves k := by
  induction k with
  | zero => rfl
  | succ k ih =>
    simp [run, ih (by omega), passAfter, show k < cut by omega]

private theorem pass_keeps_legal (g : Game B n) {f : Frame B n} (ok : f ≠ .illegal) :
    step g .pass f ≠ .illegal := by
  cases f with
  | stopped _ => simp [step]
  | illegal => contradiction
  | live t => exact (live_step_iff ..).2 (by simp [Game.legalMoves])

/-- Every finite legal prefix sits on a legal full stream. This holds even if
the prefix already closed: the stopped frame absorbs all subsequent intentions. -/
theorem extend_prefix (g : Game B n) (s : State B n) (moves : Nat → Move n) (cut : Nat)
    (valid : ∀ k, k ≤ cut → run g s moves k ≠ .illegal) :
    Legal g s (passAfter moves cut) := by
  intro k
  induction k with
  | zero => exact inspect_ok g s
  | succ k ih =>
    by_cases before : k+1 ≤ cut
    · rw [passAfter_agrees g s moves cut (k+1) before]
      exact valid _ before
    · simp only [run, passAfter, show ¬k < cut by omega, ↓reduceIte]
      exact pass_keeps_legal g ih

theorem always_pass_legal (g : Game B n) (s : State B n) :
    Legal g s (fun _ => .pass) := by
  have continuation := extend_prefix g s (fun _ => .pass) 0 (by
    intro k hk
    have : k = 0 := by omega
    subst k
    exact inspect_ok g s)
  have same : passAfter (fun _ => (Move.pass : Move n)) 0 = fun _ => .pass := by
    funext k
    simp [passAfter]
  exact same ▸ continuation

end Golver.GameModel.PlayableMoves
