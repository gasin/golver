import WaitCoreBound

/-! Individual physical turns on an uncompressed chronological history. A stream
specifies intentions on successive turns. Only moves reached before a finite
ending have to be legal. A closing move and its permanent-pass alternative are
distinguished without assuming that a stopping time has already been provided. -/
namespace Golver.GameModel.PhysicalPlay

open WaitCoreBound

variable {B : Type} {n : Nat} [DecidableEq B]

inductive FiniteEnd (B : Type) (n : Nat)
  | board (result : BoardResult)
  | mixed (state : State B n) (first : HistoryEntry B n)

inductive Ending (B : Type) (n : Nat)
  | board (result : BoardResult)
  | mixed (state : State B n) (first : HistoryEntry B n)
  | permanent (state : State B n)

def FiniteEnd.ending : FiniteEnd B n → Ending B n
  | .board result => .board result
  | .mixed s first => .mixed s first

inductive Frame (B : Type) (n : Nat)
  | live (s : State B n)
  | stopped (reason : FiniteEnd B n)
  | illegal

/-- Consistency of the cumulative resources with the starting balance and the
recorded moves. Terminal board values do not need a resource reading. -/
def Accounted (initial : Resources) (s : State B n) : Prop :=
  s.resources = WaitHistory.total s.history initial

def Frame.Accounted (initial : Resources) : Frame B n → Prop
  | .live s | .stopped (.mixed s _) => PhysicalPlay.Accounted initial s
  | .stopped (.board _) | .illegal => True

/-- Only a suffix containing a placement closes a repeated core. -/
def mixedEntry (s : State B n) : Option (HistoryEntry B n) :=
  match h : s.history.findIdx? (fun e => decide (e.core = s.core)) with
  | none => none
  | some i =>
    if (s.history.drop i).all (fun e => decide (e.move = .pass)) then none
    else some (s.history[i]'((List.findIdx?_eq_some_iff_getElem.mp h).choose))

theorem mixedEntry_none_iff (s : State B n) : mixedEntry s = none ↔ OpenHistory s := by
  unfold mixedEntry OpenHistory
  split
  next h => simp [h]
  next i h =>
    by_cases allPass : (s.history.drop i).all (fun e => decide (e.move = .pass)) = true
    · simp [allPass, h]
      simpa using allPass
    · simp [allPass, h]
      simpa using allPass

def inspect (g : Game B n) (s : State B n) : Frame B n :=
  match g.terminal s.core.board with
  | some r => .stopped (.board r)
  | none =>
    match mixedEntry s with
    | some first => .stopped (.mixed s first)
    | none => .live s

def step (g : Game B n) (m : Move n) : Frame B n → Frame B n
  | .stopped e => .stopped e
  | .illegal => .illegal
  | .live s =>
    match g.advanceContinuing s m with
    | none => .illegal
    | some (.done r) => .stopped (.board r)
    | some (.next t) => inspect g t

def run (g : Game B n) (initial : State B n) (moves : Nat → Move n) : Nat → Frame B n
  | 0 => inspect g initial
  | k+1 => step g (moves k) (run g initial moves k)

def Legal (g : Game B n) (initial : State B n) (moves : Nat → Move n) : Prop :=
  ∀ k, run g initial moves k ≠ .illegal

private theorem step_balance {g : Game B n} {m : Move n} {s t : State B n} {r : Resources}
    (account : Accounted r s) (st : g.advanceContinuing s m = some (.next t)) : Accounted r t := by
  cases ba : g.boardAfter s.core m with
  | none => simp [Game.advanceContinuing, ba] at st
  | some b =>
    cases term : g.terminal b <;> simp [Game.advanceContinuing, ba, term] at st
    cases st
    unfold Accounted at account ⊢
    rw [← WaitHistory.total_eq_updates] at account ⊢
    simp [List.foldl_append, ← account]

private theorem inspect_balance (g : Game B n) {s : State B n} {r : Resources}
    (h : Accounted r s) : (inspect g s).Accounted r := by
  unfold inspect
  split
  · trivial
  · split <;> exact h

theorem run_balance (g : Game B n) {s : State B n} {r : Resources} (h : Accounted r s)
    (m : Nat → Move n) (k : Nat) : (run g s m k).Accounted r := by
  induction k with
  | zero => exact inspect_balance g h
  | succ k ih =>
    rw [run]
    cases fr : run g s m k with
    | illegal => trivial
    | stopped e =>
      rw [fr] at ih
      exact ih
    | live t =>
      rw [fr] at ih
      cases arrived : g.advanceContinuing t (m k) with
      | none => simp [step, arrived, Frame.Accounted]
      | some a =>
        cases a with
        | done result => simp [step, arrived, Frame.Accounted]
        | next u => simpa only [step, arrived] using inspect_balance g (step_balance ih arrived)

private theorem inspect_live {g : Game B n} {s t : State B n}
    (h : inspect g s = .live t) : s = t ∧ OpenHistory t := by
  cases b : g.terminal s.core.board <;> simp [inspect, b] at h
  cases m : mixedEntry s <;> simp [m] at h
  exact ⟨h, h ▸ (mixedEntry_none_iff _).mp m⟩

theorem step_live {g : Game B n} {m : Move n} {s t : State B n}
    (h : step g m (.live s) = .live t) :
    g.advanceContinuing s m = some (.next t) ∧ OpenHistory t := by
  cases a : g.advanceContinuing s m <;> simp [step, a] at h
  rename_i next
  cases next with
  | done r => contradiction
  | next u =>
    obtain ⟨rfl, hopen⟩ := inspect_live h
    exact ⟨rfl, hopen⟩

theorem stopped_persists {g : Game B n} {s : State B n} {m : Nat → Move n}
    {i k : Nat} {e : FiniteEnd B n} (h : run g s m i = .stopped e) (later : i ≤ k) :
    run g s m k = .stopped e := by
  induction later with
  | refl => exact h
  | step _ ih => simp only [run, ih, step]

/-- The stored first occurrence in a mixed cycle matches the model's
chronological revisit lookup, even if earlier passes are present. -/
theorem mixedEntry_first {s : State B n} {first : HistoryEntry B n}
    (hit : mixedEntry s = some first) :
    s.revisit = some first ∧ ¬ OpenHistory s := by
  constructor
  · unfold mixedEntry at hit
    split at hit
    · contradiction
    · rename_i i h
      split at hit
      · contradiction
      · rw [State.revisit, List.find?_eq_bind_findIdx?_getElem?, h]
        have lt := (List.findIdx?_eq_some_iff_getElem.mp h).choose
        simpa [List.getElem?_eq_getElem lt] using hit
  · intro opened
    rw [(mixedEntry_none_iff _).mpr opened] at hit
    contradiction

/-- Independent chronological scanning agrees with the indexed physical closing
guard, including the test for a board play in the suffix. -/
theorem mixedEntry_observe {s : State B n} {first : HistoryEntry B n}
    (hit : mixedEntry s = some first) :
    (WaitHistory.observe (fun e => decide (e.core = s.core)) s.history).first =
      some (first, true) := by
  rw [WaitHistory.observe_first]
  unfold mixedEntry at hit
  split at hit
  · contradiction
  · rename_i i hi
    split at hit
    · contradiction
    · rename_i notAll
      cases hit
      have placed : ∃ e ∈ s.history.drop i, e.move ≠ .pass := by simpa using notAll
      obtain ⟨e, he, move⟩ := placed
      have lt := (List.findIdx?_eq_some_iff_getElem.mp hi).choose
      simp only [hi, Option.bind_some, List.getElem?_eq_getElem lt, Option.map_some,
        Option.some.injEq, Prod.mk.injEq, true_and]
      apply List.any_eq_true.mpr
      refine ⟨e, he, ?_⟩
      change (match e.move with | .pass => false | .play _ => true) = true
      cases m : e.move with
      | pass => exact (move m).elim
      | play => rfl

private theorem inspect_stopped_mixed {g : Game B n} {s t : State B n} {e : HistoryEntry B n}
    (h : inspect g s = .stopped (.mixed t e)) :
    g.terminal t.core.board = none ∧ mixedEntry t = some e := by
  unfold inspect at h
  split at h
  · cases h
  · rename_i ht
    split at h
    · rename_i f hf
      cases h
      exact ⟨ht, hf⟩
    · contradiction

private theorem run_stopped_mixed {g : Game B n} {s t : State B n} {e : HistoryEntry B n}
    {m : Nat → Move n} {k} (h : run g s m k = .stopped (.mixed t e)) :
    g.terminal t.core.board = none ∧ mixedEntry t = some e := by
  induction k with
  | zero => exact inspect_stopped_mixed h
  | succ k ih =>
    rw [run] at h
    cases fr : run g s m k <;> simp only [fr, step] at h
    case live u =>
      split at h
      · cases h
      · cases h
      · exact inspect_stopped_mixed h
    case stopped e' =>
      cases h
      exact ih fr
    case illegal => contradiction

private theorem run_live_inspected {g : Game B n} {s t : State B n} {m : Nat → Move n} {k}
    (h : run g s m k = .live t) : inspect g t = .live t := by
  cases k with
  | zero =>
    change inspect g s = .live t at h
    obtain ⟨rfl, _⟩ := inspect_live h
    exact h
  | succ k =>
    rw [run] at h
    cases fr : run g s m k <;> rw [fr] at h
    case live u =>
      have next := (step_live h).1
      simpa only [step, next] using h
    case stopped => contradiction
    case illegal => contradiction

/-- Restarting at a reached live state with its complete history gives the
very same subsequent frames under the tail of the input stream. -/
theorem run_from_live {g : Game B n} {s t : State B n} {m : Nat → Move n} {k}
    (h : run g s m k = .live t) (j : Nat) :
    run g t (fun i => m (k+i)) j = run g s m (k+j) := by
  induction j with
  | zero =>
    change inspect g t = run g s m k
    rw [h]
    exact run_live_inspected h
  | succ j ih =>
    change step g (m (k+j)) (run g t (fun i => m (k+i)) j) = step g (m (k+j)) (run g s m (k+j))
    rw [ih]

/-- In the infinite case, the least turn after which only clean passes occur is
unique, even if there was one earlier ko-clearing pass. Its first two passes
give a physical representative of the final wait; the state's full history
includes earlier exited waiting blocks and any history supplied at the root. -/
def CleanTail (g : Game B n) (s : State B n) (moves : Nat → Move n) (j : Nat) : Prop :=
  ∀ k, j ≤ k → moves k = .pass ∧ ∃ t, run g s moves k = .live t ∧
    t.core.koBan = Vector.replicate n false

inductive Ends (g : Game B n) (s : State B n) (m : Nat → Move n) : Ending B n → Prop
  | finite {k e} (h : run g s m k = .stopped e) : Ends g s m e.ending
  | permanent {j t} (tail : CleanTail g s m j)
      (first : ∀ k, CleanTail g s m k → j ≤ k)
      (paired : run g s m (j+2) = .live t) : Ends g s m (.permanent t)

private theorem tail_not_stopped {g : Game B n} {s : State B n} {m : Nat → Move n} {j k}
    (tail : CleanTail g s m j) {e} (h : run g s m k = .stopped e) : False := by
  obtain ⟨t, live, _⟩ := (tail (max k j) (Nat.le_max_right ..)).2
  rw [stopped_persists h (Nat.le_max_left ..)] at live
  contradiction

theorem ends_deterministic {g : Game B n} {s : State B n} {m : Nat → Move n} {a b}
    (ha : Ends g s m a) (hb : Ends g s m b) : a = b := by
  cases ha with
  | @finite k e h =>
    cases hb with
    | @finite l f q =>
      have he := stopped_persists h (Nat.le_max_left k l)
      have hf := stopped_persists q (Nat.le_max_right k l)
      rw [he] at hf
      cases hf
      rfl
    | permanent tail _ _ => exact (tail_not_stopped tail h).elim
  | @permanent j t ht first paired =>
    cases hb with
    | finite h => exact (tail_not_stopped ht h).elim
    | @permanent k u hk least same =>
      have eq : j = k := Nat.le_antisymm (first _ hk) (least _ ht)
      subst k
      rw [paired] at same
      cases same
      rfl

private theorem least_of_exists {p : Nat → Prop} (somewhere : ∃ j, p j) :
    ∃ j, p j ∧ ∀ k, p k → j ≤ k := by
  classical
  obtain ⟨n, hn⟩ := somewhere
  induction n using Nat.strongRecOn with
  | ind n ih =>
    by_cases smaller : ∃ k, k < n ∧ p k
    · obtain ⟨k, hk, yes⟩ := smaller
      exact ih k hk yes
    · exact ⟨n, hn, fun k yes => Nat.le_of_not_gt (fun lt => smaller ⟨k, lt, yes⟩)⟩

/-- Every legal intention stream has exactly one ending, including those that
never reach a finite stopping event. This is a classical statement about a
whole stream. It does not impose a search depth or return a value for illegal
moves. The domain includes all (in particular all reachable) prior histories. -/
theorem ends_unique (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (initial : State B n) (moves : Nat → Move n) (legal : Legal g initial moves) :
    ∃ z, Ends g initial moves z ∧ ∀ z', Ends g initial moves z' → z' = z := by
  classical
  suffices existence : ∃ z, Ends g initial moves z by
    obtain ⟨z, hz⟩ := existence
    exact ⟨z, hz, fun _ h => ends_deterministic h hz⟩
  by_cases finite : ∃ k e, run g initial moves k = .stopped e
  · obtain ⟨k, e, yes⟩ := finite
    exact ⟨_, .finite yes⟩
  · have lives (k) : ∃ s, run g initial moves k = .live s := by
      cases h : run g initial moves k with
      | live s => exact ⟨s, rfl⟩
      | illegal => exact (legal k h).elim
      | stopped e => exact (finite ⟨k, e, h⟩).elim
    let state (k) := (lives k).choose
    have observed (k) : run g initial moves k = .live (state k) := (lives k).choose_spec
    have physical (k) : ContinuesThrough g state moves k := by
      intro j _
      have st := observed (j+1)
      rw [run, observed j] at st
      exact step_live st
    obtain ⟨n, ht⟩ := eventually_clean_pairs g changes state moves physical
    have someTail : ∃ j, CleanTail g initial moves j :=
      ⟨n, fun k hk => ⟨(ht k hk).1, state k, observed k, (ht k hk).2.1⟩⟩
    obtain ⟨j, tail, first⟩ := least_of_exists someTail
    exact ⟨_, .permanent tail first (observed (j+2))⟩

/-- Every mixed ending records the earliest occurrence and a suffix containing
a placement. This connects actual completed plays directly to the normalized
chronological scoring lemmas. -/
theorem ends_mixed {g : Game B n} {s t : State B n} {m : Nat → Move n} {e : HistoryEntry B n}
    (ended : Ends g s m (.mixed t e)) :
    g.terminal t.core.board = none ∧ t.revisit = some e ∧
      (WaitHistory.observe (fun x => decide (x.core = t.core)) t.history).first = some (e,true) := by
  generalize which : Ending.mixed t e = z at ended
  cases ended with
  | @finite k f h =>
    cases f with
    | board => cases which
    | mixed =>
      cases which
      obtain ⟨openBoard, hit⟩ := run_stopped_mixed h
      exact ⟨openBoard, (mixedEntry_first hit).1, mixedEntry_observe hit⟩
  | permanent => cases which

/-- Mixed-cycle scores need the balance at the closing state. Every mixed
ending starting from consistent accounts inherits this equality automatically. -/
theorem mixed_balance {g : Game B n} {s t : State B n} {m : Nat → Move n}
    {e : HistoryEntry B n} {r : Resources} (h : Accounted r s) (ended : Ends g s m (.mixed t e)) :
    t.resources = WaitHistory.total t.history r := by
  generalize which : Ending.mixed t e = z at ended
  cases ended with
  | @finite k f hit =>
    cases f with
    | board => cases which
    | mixed =>
      cases which
      have balance := run_balance g h m k
      rw [hit] at balance
      exact balance
  | permanent => cases which

theorem pass_is_passed {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    {s t : State B n} (next : g.advanceContinuing s .pass = some (.next t)) :
    t = WaitBoard.passed s := by
  cases h : g.terminal s.core.board with
  | some r => simp [Game.advanceContinuing, Game.boardAfter, h] at next
  | none =>
    rw [WaitBoard.advance_pass h (changes _)] at next
    cases next
    rfl

/-- Every reported permanent wait has a concrete witness of the two clean
physical transitions that mark it. The final state's history retains both moves. -/
theorem permanent_pair {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    {s t : State B n} {m : Nat → Move n} (ended : Ends g s m (.permanent t)) :
    ∃ j a, run g s m j = .live a ∧ a.core.koBan = Vector.replicate n false ∧
      CleanTail g s m j ∧ t = WaitBoard.passed (WaitBoard.passed a) := by
  generalize which : Ending.permanent t = z at ended
  cases ended with
  | @finite k e hit => cases e <;> cases which
  | @permanent j u tail _ paired =>
    cases which
    obtain ⟨p₀, a, live₀, clean⟩ := tail j (Nat.le_refl _)
    obtain ⟨p₁, b, live₁, _⟩ := tail (j+1) (by omega)
    refine ⟨j, a, live₀, clean, tail, ?_⟩
    rw [run, live₁, p₁] at paired
    rw [run, live₀, p₀] at live₁
    rw [pass_is_passed changes (step_live paired).1, pass_is_passed changes (step_live live₁).1]

end Golver.GameModel.PhysicalPlay
