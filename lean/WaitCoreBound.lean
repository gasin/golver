import WaitBoard

namespace Golver.GameModel.WaitCoreBound

/-! Progress on the physical histories underlying a normalized wait. A pure pass run
may have any length. A revisit whose suffix contains a board move closes the branch,
even when the *last* move in that suffix was a pass. All histories in this file are
the ordinary chronological histories of `Game.advanceContinuing`. -/

variable {Board : Type} {points : Nat} [DecidableEq Board]

/-- The mixed-revisit guard, using the same earliest matching core as the model. -/
def OpenHistory (s : State Board points) : Prop :=
  ∀ i, s.history.findIdx? (fun e => decide (e.core = s.core)) = some i →
    ∀ e ∈ s.history.drop i, e.move = .pass

private theorem history_after_step {g : Game Board points} {b a : State Board points}
    {m : Move points} (step : g.advanceContinuing b m = some (.next a)) :
    a.history = b.history ++ [⟨b.core, b.resources, m⟩] := by
  cases boardAfter : g.boardAfter b.core m with
  | none => simp [Game.advanceContinuing, boardAfter] at step
  | some board =>
    cases term : g.terminal board <;> simp [Game.advanceContinuing, boardAfter, term] at step
    cases step
    rfl

/-- A board play arriving at any previously seen core necessarily closes the branch. -/
theorem fresh_after_play {before after : State Board points} {p : Fin points}
    {g : Game Board points}
    (step : g.advanceContinuing before (.play p) = some (.next after))
    (continuing : OpenHistory after) :
    after.core ∉ after.history.map HistoryEntry.core := by
  intro member
  obtain ⟨e, mem, eq⟩ := List.mem_map.mp member
  have occurs : ∃ e ∈ after.history, decide (e.core = after.core) = true :=
    ⟨e, mem, by simp [eq]⟩
  have first := List.findIdx?_eq_some_of_exists occurs
  let i := after.history.findIdx (fun e => decide (e.core = after.core))
  have lt : i < after.history.length := List.findIdx_lt_length_of_exists occurs
  let last : HistoryEntry Board points := ⟨before.core, before.resources, .play p⟩
  have hist : after.history = before.history ++ [last] := by
    simpa [last] using history_after_step step
  have le : i ≤ before.history.length := by
    rw [hist, List.length_append] at lt
    exact Nat.le_of_lt_succ (by simpa using lt)
  have lastMem : last ∈ after.history.drop i := by
    rw [hist, List.drop_append_of_le_length le]
    simp
  have impossible := continuing i first last lastMem
  cases impossible

/-- Cores arrived at by board plays in the first `n` moves, newest first. -/
def arrivals (state : Nat → State Board points) (move : Nat → Move points) :
    Nat → List (Core Board points)
  | 0 => []
  | n + 1 =>
    match move n with
    | .pass => arrivals state move n
    | .play _ => (state (n+1)).core :: arrivals state move n

/-- These first `n` transitions reached continuing states; next-state transitions
exclude board terminals, and `OpenHistory` excludes mixed revisits. -/
def ContinuesThrough (g : Game Board points) (state : Nat → State Board points)
    (move : Nat → Move points) (n : Nat) : Prop :=
  ∀ k < n, g.advanceContinuing (state k) (move k) = some (.next (state (k+1))) ∧
    OpenHistory (state (k+1))

private theorem arrivals_invariant {g : Game Board points} {state : Nat → State Board points}
    {move : Nat → Move points} {n : Nat} (run : ContinuesThrough g state move n) :
    (arrivals state move n).Nodup ∧
    ∀ c ∈ arrivals state move n,
      c = (state n).core ∨ c ∈ (state n).history.map HistoryEntry.core := by
  induction n with
  | zero => simp [arrivals]
  | succ n ih =>
    obtain ⟨nodup, prior⟩ := ih (fun k hk => run k (by omega))
    obtain ⟨step, openNext⟩ := run n (by omega)
    have hist := history_after_step step
    have oldMem : ∀ c ∈ arrivals state move n,
        c ∈ (state (n+1)).history.map HistoryEntry.core := by
      intro c hc
      rw [hist, List.map_append]
      rcases prior c hc with eq | mem
      · simp [eq]
      · exact List.mem_append_left _ mem
    cases kind : move n with
    | pass =>
      simp only [arrivals, kind]
      exact ⟨nodup, fun c hc => Or.inr (oldMem c hc)⟩
    | play p =>
      rw [kind] at step
      have fresh := fresh_after_play step openNext
      simp only [arrivals, kind, List.nodup_cons, List.mem_cons]
      exact ⟨⟨fun repeated => fresh (oldMem _ repeated), nodup⟩,
        fun c hc => hc.elim Or.inl (fun hm => Or.inr (oldMem c hm))⟩

theorem board_arrivals_nodup {g : Game Board points} {state : Nat → State Board points}
    {move : Nat → Move points} {n : Nat} (run : ContinuesThrough g state move n) :
    (arrivals state move n).Nodup := (arrivals_invariant run).1

/-- There is a uniform bound on board moves in every continuing prefix, regardless
of the number of intervening passes. A final capturing or revisiting move may end it. -/
theorem board_moves_bounded {g : Game Board points} {state : Nat → State Board points}
    {move : Nat → Move points} {n : Nat} (run : ContinuesThrough g state move n) :
    (arrivals state move n).length ≤ g.observationBound :=
  g.length_le_observationBound (board_arrivals_nodup run)

omit [DecidableEq Board] in
private theorem count_mono (state : Nat → State Board points) (move : Nat → Move points)
    {n m : Nat} (h : n ≤ m) :
    (arrivals state move n).length ≤ (arrivals state move m).length := by
  induction h with
  | refl => exact Nat.le_refl _
  | step h ih =>
    apply Nat.le_trans ih
    rename_i k
    cases eq : move k <;> simp [arrivals, eq]

/-- An infinite continuing physical play eventually consists entirely of passes.
It cannot exit an infinite succession of different waiting intervals by board plays. -/
theorem eventually_only_passes (g : Game Board points) (state : Nat → State Board points)
    (move : Nat → Move points) (run : ∀ n, ContinuesThrough g state move n) :
    ∃ n, ∀ k, n ≤ k → move k = .pass := by
  apply Classical.byContradiction
  intro never
  have later (n : Nat) : ∃ k, n ≤ k ∧ move k ≠ .pass := by
    apply Classical.byContradiction
    intro noMove
    apply never
    refine ⟨n, fun k hk => ?_⟩
    apply Classical.byContradiction
    intro played
    exact noMove ⟨k, hk, played⟩
  have unbounded (m : Nat) : ∃ n, m ≤ (arrivals state move n).length := by
    induction m with
    | zero => exact ⟨0, Nat.zero_le _⟩
    | succ m ih =>
      obtain ⟨n, hn⟩ := ih
      obtain ⟨k, hk, played⟩ := later n
      have le := count_mono state move hk
      refine ⟨k+1, ?_⟩
      cases action : move k with
      | pass => exact False.elim (played action)
      | play p =>
        simp only [arrivals, action, List.length_cons]
        omega
  obtain ⟨n, large⟩ := unbounded (g.observationBound+1)
  have small := board_moves_bounded (run n)
  omega

/-- In a game where every legal placement changes the board, a physical pass clears
the ko ban. This is the real-board hypothesis; abstract games may allow null plays. -/
private theorem core_after_pass {g : Game Board points}
    (changes : ∀ b t p, g.place b t p ≠ some b) {before after : State Board points}
    (step : g.advanceContinuing before .pass = some (.next after)) :
    after.core = Core.initial before.core.board before.core.turn.opponent points := by
  cases openBoard : g.terminal before.core.board with
  | some r => simp [Game.advanceContinuing, Game.boardAfter, openBoard] at step
  | none =>
    rw [WaitBoard.advance_pass openBoard (changes _)] at step
    cases step
    rfl

/-- For real-board passes an infinite continuing run reaches an alternating pair of
ko-free cores, so the eventual pass-only suffix actually qualifies as a stable wait. -/
theorem eventually_clean_pairs (g : Game Board points)
    (changes : ∀ b t p, g.place b t p ≠ some b)
    (state : Nat → State Board points) (move : Nat → Move points)
    (run : ∀ n, ContinuesThrough g state move n) :
    ∃ n, ∀ k, n ≤ k → move k = .pass ∧
      (state k).core.koBan = Vector.replicate points false ∧
      (state (k+2)).core = (state k).core := by
  obtain ⟨start, passes⟩ := eventually_only_passes g state move run
  have next (k) (hk : start ≤ k) :
      (state (k+1)).core = Core.initial (state k).core.board (state k).core.turn.opponent points := by
    apply core_after_pass changes
    simpa [passes k hk] using (run (k+1) k (by omega)).1
  refine ⟨start+1, ?_⟩
  intro k hk
  have empty : (state k).core.koBan = Vector.replicate points false := by
    cases k with
    | zero => omega
    | succ j => rw [next j (by omega)]; rfl
  refine ⟨passes k (by omega), empty, ?_⟩
  rw [next (k+1) (by omega), next k (by omega)]
  have involutive (t : Side) : t.opponent.opponent = t := by cases t <;> rfl
  cases c : (state k).core with
  | mk b t bans =>
    simp [c] at empty
    simp [Core.initial, involutive, empty]

/-- Unique cores observed at the root of a recursive subproblem, including the current core. -/
def seenCores (s : State Board points) : List (Core Board points) :=
  (s.core :: s.history.map HistoryEntry.core).eraseDups

@[simp] private theorem mem_seen {c : Core Board points} {s : State Board points} :
    c ∈ seenCores s ↔ c = s.core ∨ c ∈ s.history.map HistoryEntry.core := by
  simp [seenCores]

private theorem nodup_dedup {α : Type} [DecidableEq α] (xs : List α) : xs.eraseDups.Nodup := by
  match xs with
  | [] => simp
  | a :: as =>
    rw [List.eraseDups_cons, List.nodup_cons]
    exact ⟨by simp, nodup_dedup _⟩
termination_by xs.length
decreasing_by have := List.length_filter_le (fun b => !(b == a)) as; simp; omega

private theorem seen_nodup (s : State Board points) : (seenCores s).Nodup :=
  nodup_dedup _

private theorem seen_into_next_history {g : Game Board points} {s t : State Board points}
    {m : Move points} (step : g.advanceContinuing s m = some (.next t)) :
    ∀ c ∈ seenCores s, c ∈ t.history.map HistoryEntry.core := by
  intro c hc
  rw [history_after_step step, List.map_append]
  rcases mem_seen.mp hc with rfl | old
  · simp
  · exact List.mem_append_left _ old

/-- Two actual representatives of the same clean block have identical sets of
observed cores, in both directions. This also covers switching back to the
shorter physical representative at the second phase. -/
theorem seen_wait_phases (s : State Board points) (c : Core Board points) :
    c ∈ seenCores (WaitBoard.followPasses s 3) ↔
    c ∈ seenCores (WaitBoard.followPasses s 2) := by
  have same := congrArg Prod.fst (WaitBoard.odd_frame s 1)
  change (WaitBoard.followPasses s 3).core = (WaitBoard.passed s).core at same
  simp only [mem_seen, same]
  simp [WaitBoard.followPasses, WaitBoard.passed, or_assoc, or_left_comm, or_comm]

/-- Each additional observed core decreases the main component. On passing from
a fresh core to the first stable repeat with no new core, the low bit decreases. -/
def callRank (g : Game Board points) (s : State Board points) : Nat :=
  2 * (g.observationBound - (seenCores s).length) + (if s.revisit = none then 1 else 0)

private theorem rank_of_more {g : Game Board points} {s t : State Board points}
    (more : (seenCores s).length < (seenCores t).length) : callRank g t < callRank g s := by
  have bounded := g.length_le_observationBound (seen_nodup t)
  unfold callRank
  split <;> split <;> omega

private theorem more_after_fresh {s t : State Board points}
    (old : ∀ c ∈ seenCores s, c ∈ t.history.map HistoryEntry.core)
    (fresh : t.core ∉ t.history.map HistoryEntry.core) :
    (seenCores s).length < (seenCores t).length := by
  have distinct : (t.core :: seenCores s).Nodup :=
    List.nodup_cons.mpr ⟨fun occurred => fresh (old _ occurred), seen_nodup s⟩
  have sub : t.core :: seenCores s ⊆ seenCores t := by
    intro c hc
    exact mem_seen.mpr ((List.mem_cons.mp hc).elim Or.inl (fun h => Or.inr (old c h)))
  exact distinct.length_le_of_subset sub

/-- `Subproblem child parent` excludes terminal leaves. Pure toggles within a wait
are handled by the wait rule rather than by recursive subproblem calls. -/
inductive Subproblem (g : Game Board points) : State Board points → State Board points → Prop where
  | ordinary {s t : State Board points} {m : Move points}
      (fresh : s.revisit = none)
      (step : g.advanceContinuing s m = some (.next t)) : Subproblem g t s
  | boardExit {s phase t : State Board points} {p : Fin points}
      (keepsSeen : ∀ c ∈ seenCores s, c ∈ seenCores phase)
      (step : g.advanceContinuing phase (.play p) = some (.next t))
      (continuing : OpenHistory t) : Subproblem g t s

theorem subproblem_decreases {g : Game Board points} {s t : State Board points}
    (child : Subproblem g t s) : callRank g t < callRank g s := by
  cases child with
  | ordinary fresh step =>
    have old := seen_into_next_history step
    by_cases newCore : t.revisit = none
    · exact rank_of_more (more_after_fresh old ((State.revisit_none_iff t).mp newCore))
    · have sub : seenCores s ⊆ seenCores t := fun c hc => mem_seen.mpr (Or.inr (old c hc))
      have le := (seen_nodup s).length_le_of_subset sub
      simp [callRank, fresh, newCore]
      omega
  | boardExit keepsSeen step continuing =>
    exact rank_of_more (more_after_fresh
      (fun c hc => seen_into_next_history step c (keepsSeen c hc))
      (fresh_after_play step continuing))

theorem subproblem_wellFounded (g : Game Board points) : WellFounded (Subproblem g) :=
  Subrelation.wf (fun h => subproblem_decreases h) (measure (callRank g)).wf

end Golver.GameModel.WaitCoreBound
