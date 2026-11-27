import PlayNormalization
import WaitOrder

/-! Finite raw play may repeat a resource-changing loop an arbitrary number
of times before entering a neutral cycle. The score reported for that last
cycle is its existing single-cycle score, not a rule for unrestricted play. -/
namespace Golver.GameModel.ResourcePump

inductive Board where
  | root | waiting | next | entry | second | third | fourth
  deriving DecidableEq, Repr

/-- Root–waiting–next–root is the resource-changing lap. The defender passes
at waiting before the attacker places. Point 1 at root exits to a fresh
four-board cycle whose moves consume neither passes nor ko threats. -/
def game : Game Board 2 where
  boards := [.root, .waiting, .next, .entry, .second, .third, .fourth]
  covers := by intro b; cases b <;> simp
  terminal _ := none
  place b _ p := match b, p.val with
    | .root, 0 => some .waiting
    | .waiting, 0 => some .next
    | .next, 0 => some .root
    | .root, 1 | .fourth, 0 => some .entry
    | .entry, 0 => some .second
    | .second, 0 => some .third
    | .third, 0 => some .fourth
    | _, _ => none

private abbrev Hist := List (HistoryEntry Board 2)

private def pos (b : Board) (s : Side) (p : Int) (h : Hist) : State Board 2 :=
  ⟨Core.initial b s 2, ⟨p, 0⟩, h⟩

private def record (b : Board) (s : Side) (p : Int) (m : Move 2) : HistoryEntry Board 2 :=
  ⟨Core.initial b s 2, ⟨p, 0⟩, m⟩

def follow : List (Move 2) → State Board 2 → Option (State Board 2)
  | [], s => some s
  | m :: rest, s => match game.advanceContinuing s m with
    | some (.next t) => follow rest t
    | _ => none

private theorem follow_append (xs ys : List (Move 2)) (s : State Board 2) :
    follow (xs ++ ys) s = (follow xs s).bind (follow ys) := by
  induction xs generalizing s with
  | nil => rfl
  | cons m xs ih =>
    simp only [List.cons_append, follow]
    cases h : game.advanceContinuing s m with
    | none => rfl
    | some action => cases action with
      | done _ => rfl
      | next t => exact ih t

private def lapMoves : List (Move 2) := [.play 0, .pass, .play 0, .play 0]

private def lapHistory (p : Int) : Hist :=
  [record .root .attack p (.play 0), record .waiting .defense p .pass,
   record .waiting .attack (p+1) (.play 0), record .next .defense (p+1) (.play 0)]

private theorem lap_correct (p : Int) (h : Hist) :
    follow lapMoves (pos .root .attack p h) = some (pos .root .attack (p+1) (h ++ lapHistory p)) := by
  change some (pos .root .attack ((((p+0)+1)+0)+0)
    ((((h ++ [record .root .attack p (.play 0)]) ++ [record .waiting .defense (p+0) .pass]) ++
      [record .waiting .attack ((p+0)+1) (.play 0)]) ++
      [record .next .defense (((p+0)+1)+0) (.play 0)])) = _
  simp [lapHistory, List.append_assoc]

def laps : Nat → List (Move 2)
  | 0 => []
  | n+1 => laps n ++ lapMoves

private def history : Nat → Hist
  | 0 => []
  | n+1 => history n ++ lapHistory n

def start := State.initial (Core.initial Board.root .attack 2)

def afterLaps (n : Nat) := pos .root .attack n (history n)

/-- Every lap is physically legal, returns the same full core and adds exactly
one defender pass. All boards, turns and ko bans at the lap boundaries agree. -/
theorem pump (n : Nat) : follow (laps n) start = some (afterLaps n) ∧
    (afterLaps n).core = start.core ∧ (afterLaps n).resources = ⟨n, 0⟩ := by
  refine ⟨?_, rfl, rfl⟩
  induction n with
  | zero => rfl
  | succ n ih =>
    simpa [laps, follow_append, ih, afterLaps, history] using lap_correct n (history n)

theorem distinct_resources {n m : Nat} (different : n ≠ m) :
    (afterLaps n).resources ≠ (afterLaps m).resources := by
  intro same
  apply different
  exact Int.ofNat_inj.mp (congrArg Resources.passes same)

/-- The number of reachable physical history records grows without bound
even while the full board core stays fixed. -/
theorem turns_after_laps (n : Nat) :
    (laps n).length = 4*n ∧ (afterLaps n).history.length = 4*n := by
  change (laps n).length = 4*n ∧ (history n).length = 4*n
  induction n with
  | zero => exact ⟨rfl, rfl⟩
  | succ n ih =>
    simp [laps, history, lapMoves, lapHistory, ih.1, ih.2, Nat.mul_succ]

private def exitMoves : List (Move 2) :=
  [.play 1, .play 0, .play 0, .play 0, .play 0]

private def cycleHistory (p : Int) : Hist :=
  [record .entry .defense p (.play 0), record .second .attack p (.play 0),
   record .third .defense p (.play 0), record .fourth .attack p (.play 0)]

private def close (p : Int) (h : Hist) :=
  pos .entry .defense p (h ++ ([record .root .attack p (.play 1)] ++ cycleHistory p))

private theorem exit_correct (p : Int) (h : Hist) :
    follow exitMoves (pos .root .attack p h) = some (close p h) := by
  change some (pos .entry .defense (((((p+0)+0)+0)+0)+0)
    (((((h ++ [record .root .attack p (.play 1)]) ++ [record .entry .defense (p+0) (.play 0)]) ++
      [record .second .attack ((p+0)+0) (.play 0)]) ++ [record .third .defense (((p+0)+0)+0) (.play 0)]) ++
      [record .fourth .attack ((((p+0)+0)+0)+0) (.play 0)])) = _
  simp [close, cycleHistory, List.append_assoc]

def finalState (n : Nat) := close n (history n)

def firstEntry (n : Nat) := record .entry .defense n (.play 0)

private theorem fresh_entry (n : Nat) :
    (history n).find? (fun e => decide (e.core = Core.initial .entry .defense 2)) = none := by
  induction n with
  | zero => rfl
  | succ n ih =>
    rw [history, List.find?_append, ih]
    rfl

/-- The earlier resource-changing laps can be exited legally. The new core is
fresh before the exit and its first return encloses exactly four placements.
The resource drift on those four moves is zero. -/
theorem neutral_after_laps (n : Nat) :
    follow (laps n ++ exitMoves) start = some (finalState n) ∧
    (finalState n).revisit = some (firstEntry n) ∧
    (finalState n).history.drop ((history n).length + 1) = cycleHistory n ∧
    (finalState n).resources.sub (firstEntry n).resources = Resources.zero := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · rw [follow_append, (pump n).1]
    exact exit_correct n (history n)
  · unfold State.revisit finalState close pos
    rw [List.find?_append, fresh_entry]
    rfl
  · simp [finalState, close, pos]
  · change (⟨(n : Int) - n, 0 - 0⟩ : Resources) = ⟨0,0⟩
    simp

def neutralLaps : Nat → List (Move 2)
  | 0 => []
  | k+1 => neutralLaps k ++ [.play 0, .play 0, .play 0, .play 0]

private theorem neutral_lap (p : Int) (h : Hist) :
    follow [.play 0, .play 0, .play 0, .play 0] (pos .entry .defense p h) =
      some (pos .entry .defense p (h ++ cycleHistory p)) := by
  change some (pos .entry .defense ((((p+0)+0)+0)+0)
    ((((h ++ [record .entry .defense p (.play 0)]) ++ [record .second .attack (p+0) (.play 0)]) ++
      [record .third .defense ((p+0)+0) (.play 0)]) ++
      [record .fourth .attack (((p+0)+0)+0) (.play 0)])) = _
  simp [cycleHistory, List.append_assoc]

/-- After the first neutral return the same four placements can be taken
arbitrarily many further times while retaining all the resources from the prefix. -/
theorem neutral_repetitions (n k : Nat) :
    ∃ h : Hist, follow ((laps n ++ exitMoves) ++ neutralLaps k) start =
      some (pos .entry .defense n h) := by
  rw [follow_append, (neutral_after_laps n).1]
  change ∃ h, follow (neutralLaps k) (finalState n) = some (pos .entry .defense n h)
  induction k with
  | zero => exact ⟨_, rfl⟩
  | succ k ih =>
    obtain ⟨h, prior⟩ := ih
    rw [neutralLaps, follow_append, prior]
    exact ⟨_, neutral_lap n h⟩

/-- Apply the actual first-entry mixed-cycle scorer to the selected *last*
cycle. No claim is made that unrestricted play must stop on this visit. -/
def candidate (n : Nat) :=
  InfinitePass.repeatAt .zero (PlayNormalization.canonical (finalState n)) (firstEntry n)

theorem candidate_is_ko (n : Nat) :
    ∃ order, candidate n = InfinitePass.Value.ko ⟨n, 0⟩ order := by
  let t := PlayNormalization.canonical (finalState n)
  refine ⟨InfinitePass.makeTieBreak t.intervals t.finite.history, ?_⟩
  unfold candidate InfinitePass.repeatAt
  change (match ((finalState n).resources.sub (firstEntry n).resources).compare Resources.zero with
    | .lt => _
    | .gt => _
    | .eq => _) = _
  rw [(neutral_after_laps n).2.2.2]
  change InfinitePass.Value.ko ⟨0 + (n : Int), 0⟩ _ = _
  simp [t]

/-- An unbounded strictly increasing family even in the comparison that
identifies different consumption-order encodings when they tie. -/
theorem candidate_strict {n m : Nat} (smaller : n < m) :
    (candidate n).compare (candidate m) = .lt := by
  obtain ⟨a, ha⟩ := candidate_is_ko n
  obtain ⟨b, hb⟩ := candidate_is_ko m
  rw [ha, hb]
  have lt : compare (n : Int) (m : Int) = .lt := Int.compare_eq_lt.mpr (by omega)
  simp [InfinitePass.Value.compare, Resources.compare, lt]

/-- No finite table assigning a fixed score to each key can reproduce every
candidate. Among its first k+1 inputs a table with k keys must merge two
strictly different scores. This concerns storing absolute outcomes in the
key alone; it permits a separate unbounded resource parameter. -/
theorem no_finite_score_table (k : Nat) (bucket : Nat → Fin k)
    (read : Fin k → InfinitePass.Score) :
    ¬ ∀ n, (candidate n).score = read (bucket n) := by
  intro exactTable
  have apart {n m : Nat} (less : n < m) : bucket n ≠ bucket m := by
    intro same
    have tie : (candidate n).score = (candidate m).score := by rw [exactTable, exactTable, same]
    have equal := (InfinitePass.Value.score_eq_iff ..).mp tie
    rw [candidate_strict less] at equal
    contradiction
  have distinct {n m : Nat} (different : n ≠ m) : bucket n ≠ bucket m := by
    by_cases less : n < m
    · exact apart less
    · exact Ne.symm (apart (show m < n by omega))
  have keys : ((List.range (k+1)).map bucket).Nodup :=
    List.pairwise_map.mpr (List.nodup_range.imp distinct)
  have bound := keys.length_le_of_subset
    (l₂ := List.finRange k) (fun i _ => List.mem_finRange i)
  have impossible : k+1 ≤ k := by simpa using bound
  omega

end Golver.GameModel.ResourcePump
