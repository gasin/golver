import PhysicalPlay

/-! Alternative play interpretation: a board terminal ends play; a return to
an earlier core permits another choice. Each turn uses the same board transition
and the same ko charge as the main model. No payoff is assigned here to an
infinite succession of board moves. -/
namespace Golver.GameModel.ContinuingPlay

variable {B : Type} {n : Nat} [DecidableEq B]

/-- A legal move after a revisit is subject to the usual board and ko rules. -/
def run (g : Game B n) (initial : State B n) (moves : Nat → Move n) :
    Nat → Option (AdvanceResult B n)
  | 0 => some (match g.terminal initial.core.board with
    | some r => .done r
    | none => .next initial)
  | k+1 =>
    match run g initial moves k with
    | none => none
    | some (.done r) => some (.done r)
    | some (.next s) => g.advanceContinuing s (moves k)

def Legal (g : Game B n) (initial : State B n) (moves : Nat → Move n) : Prop :=
  ∀ k, run g initial moves k ≠ none

def Follows (g : Game B n) (initial : State B n) (moves : Nat → Move n)
    (states : Nat → State B n) : Prop :=
  ∀ k, run g initial moves k = some (.next (states k))

/-- The full core and resources repeat every two passes after all bans clear.
The chronological history continues to grow. -/
def CleanTail (states : Nat → State B n) (moves : Nat → Move n) : Prop :=
  ∃ j, ∀ k, j ≤ k → moves k = .pass ∧
    (states k).core.koBan = Vector.replicate n false ∧
    WaitBoard.frame (states (k+2)) = WaitBoard.frame (states k)

/-- Some board/turn/ban triple is arrived at by placements at unbounded times.
The moves taken between such arrivals need not repeat. -/
def RecurrentCore (states : Nat → State B n) (moves : Nat → Move n) : Prop :=
  ∃ c : Core B n, ∀ j, ∃ k, j ≤ k ∧ moves k ≠ .pass ∧ (states (k+1)).core = c

inductive Kind where
  | terminal
  | permanentPass
  | recurrentPlacement
  deriving DecidableEq

def Exhibits (g : Game B n) (initial : State B n) (moves : Nat → Move n) : Kind → Prop
  | .terminal => ∃ k r, run g initial moves k = some (.done r)
  | .permanentPass => ∃ states, Follows g initial moves states ∧ CleanTail states moves
  | .recurrentPlacement => ∃ states, Follows g initial moves states ∧ RecurrentCore states moves

theorem follows_step {g : Game B n} {s : State B n} {m : Nat → Move n} {states}
    (path : Follows g s m states) (k) :
    g.advanceContinuing (states k) (m k) = some (.next (states (k+1))) := by
  have h := path (k+1)
  rw [run, path k] at h
  exact h

private theorem clean_tail {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    {s : State B n} {m : Nat → Move n} {states}
    (path : Follows g s m states) {j : Nat} (onlyPass : ∀ k, j ≤ k → m k = .pass) :
    CleanTail states m := by
  have next (k) (hk : j ≤ k) : states (k+1) = WaitBoard.passed (states k) := by
    apply PhysicalPlay.pass_is_passed changes
    simpa only [onlyPass k hk] using follows_step path k
  refine ⟨j+1, fun k hk => ⟨onlyPass k (by omega), ?_, ?_⟩⟩
  · cases k with
    | zero => omega
    | succ i => rw [next i (by omega)]; rfl
  · have free : (states k).core.koBan = Vector.replicate n false := by
      cases k with
      | zero => omega
      | succ i => rw [next i (by omega)]; rfl
    rw [next (k+1) (by omega), next k (by omega)]
    have pair := WaitBoard.positive_even_frame (states k) 0
    change WaitBoard.frame (WaitBoard.passed (WaitBoard.passed (states k))) =
      (Core.initial (states k).core.board (states k).core.turn n, (states k).resources) at pair
    rw [pair]
    cases h : states k with
    | mk c r hist =>
      cases c
      simp [h] at free
      simp [Core.initial, WaitBoard.frame, free]

omit [DecidableEq B] in
/-- Infinite pigeonhole principle for physical arrival cores using the model's
finite observation bound. The qualifying indices may be arbitrarily sparse. -/
private theorem recurrent_of_frequent (g : Game B n) (seq : Nat → Core B n) (p : Nat → Prop)
    (often : ∀ j, ∃ k, j ≤ k ∧ p k) :
    ∃ c, ∀ j, ∃ k, j ≤ k ∧ p k ∧ seq k = c := by
  classical
  apply Classical.byContradiction
  intro absent
  have eventual (c : Core B n) : ∃ j, ∀ k, j ≤ k → p k → seq k ≠ c := by
    apply Classical.byContradiction
    intro nowhere
    apply absent
    refine ⟨c, fun j => ?_⟩
    apply Classical.byContradiction
    intro missed
    exact nowhere ⟨j, fun k hk hp eq => missed ⟨k,hk,hp,eq⟩⟩
  have avoids (xs : List (Core B n)) : ∃ j, ∀ k, j ≤ k → p k → seq k ∉ xs := by
    induction xs with
    | nil => exact ⟨0, by simp⟩
    | cons c cs ih =>
      obtain ⟨i, head⟩ := eventual c
      obtain ⟨j, tail⟩ := ih
      refine ⟨max i j, fun k hk hp => ?_⟩
      simp [head k (Nat.le_trans (Nat.le_max_left ..) hk) hp,
        tail k (Nat.le_trans (Nat.le_max_right ..) hk) hp]
  have arbitrary (count : Nat) : ∃ xs : List (Core B n), xs.Nodup ∧ xs.length = count := by
    induction count with
    | zero => exact ⟨[], by simp⟩
    | succ count ih =>
      obtain ⟨xs, distinct, len⟩ := ih
      obtain ⟨j, excludes⟩ := avoids xs
      obtain ⟨k, hk, yes⟩ := often j
      exact ⟨seq k :: xs, List.nodup_cons.mpr ⟨excludes k hk yes, distinct⟩, by simp [len]⟩
  obtain ⟨tooMany, distinct, len⟩ := arbitrary (g.observationBound+1)
  have bound := g.length_le_observationBound distinct
  omega

/-- With mixed cycles open this classification describes every legal trajectory.
A nonterminal infinite stream with infinitely many placements can never be
classified solely by the eventual permanent-pass rule. -/
theorem exhaustive (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (s : State B n) (m : Nat → Move n) (legal : Legal g s m) :
    ∃ k, Exhibits g s m k := by
  classical
  by_cases terminal : Exhibits g s m .terminal
  · exact ⟨_, terminal⟩
  · have lives (k) : ∃ t, run g s m k = some (.next t) := by
      cases hk : run g s m k with
      | none => exact (legal k hk).elim
      | some a => cases a with
        | done r => exact (terminal ⟨k,r,hk⟩).elim
        | next t => exact ⟨t, rfl⟩
    let states (k) := (lives k).choose
    have path : Follows g s m states := fun k => (lives k).choose_spec
    by_cases stays : ∃ j, ∀ k, j ≤ k → m k = .pass
    · obtain ⟨j, passes⟩ := stays
      exact ⟨.permanentPass, states, path, clean_tail changes path passes⟩
    · have often : ∀ j, ∃ k, j ≤ k ∧ m k ≠ .pass := by
        intro j
        apply Classical.byContradiction
        intro no
        apply stays
        refine ⟨j, fun k hk => ?_⟩
        apply Classical.byContradiction
        exact fun neq => no ⟨k, hk, neq⟩
      exact ⟨.recurrentPlacement, states, path,
        recurrent_of_frequent g (fun k => (states (k+1)).core) _ often⟩

private theorem finite_ne_infinite {g : Game B n} {s : State B n} {m : Nat → Move n} {states}
    (finite : Exhibits g s m .terminal) (path : Follows g s m states) : False := by
  obtain ⟨k, r, hk⟩ := finite
  have h := path k
  rw [hk] at h
  cases h

omit [DecidableEq B] in
private theorem pass_ne_placement {m : Nat → Move n} {a b : Nat → State B n}
    (passes : CleanTail a m) (placements : RecurrentCore b m) : False := by
  obtain ⟨j, tail⟩ := passes
  obtain ⟨c, frequent⟩ := placements
  obtain ⟨k, hk, board, _⟩ := frequent j
  exact board (tail k hk).1

theorem unique_kind (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (s : State B n) (m : Nat → Move n) (legal : Legal g s m) :
    ∃ k, Exhibits g s m k ∧ ∀ k', Exhibits g s m k' → k' = k := by
  obtain ⟨k, hk⟩ := exhaustive g changes s m legal
  refine ⟨k, hk, ?_⟩
  intro j hj
  cases k <;> cases j <;> first
    | rfl
    | exact (finite_ne_infinite hk hj.choose_spec.1).elim
    | exact (finite_ne_infinite hj hk.choose_spec.1).elim
    | exact (pass_ne_placement hk.choose_spec.2 hj.choose_spec.2).elim
    | exact (pass_ne_placement hj.choose_spec.2 hk.choose_spec.2).elim

end Golver.GameModel.ContinuingPlay
