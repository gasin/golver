import PeriodObservation
import ScoreLimit

/-! One-sided resource drift on *all actual closed segments of a play*.
Successive visits may follow unrelated routes and need not become periodic. -/
namespace Golver.GameModel.OneSidedRecurrence

open PeriodObservation Golver.PeriodLearner
variable {B : Type} {n : Nat} [DecidableEq B]

omit [DecidableEq B] in
/-- Every sufficiently late observation repeats some earlier full core. The
cutoff is specific to this run; rare first visits can be arbitrarily late. -/
theorem late_returns (g : Game B n) (states : Nat → State B n) :
    ∃ N, ∀ k ≥ N, ∃ i < k, (states i).core = (states k).core := by
  classical
  have bound (xs : List (Core B n)) :
      ∃ N, ∀ c ∈ xs, (∃ k, (states k).core = c) → ∃ i < N, (states i).core = c := by
    induction xs with
    | nil => exact ⟨0,by simp⟩
    | cons c cs ih =>
      obtain ⟨N,old⟩ := ih
      by_cases occurs : ∃ k, (states k).core = c
      · obtain ⟨k,hit⟩ := occurs
        refine ⟨max N (k+1),fun t mem ht => ?_⟩
        rcases List.mem_cons.mp mem with rfl | inside
        · exact ⟨k,by omega,hit⟩
        · obtain ⟨i,lt,yes⟩ := old t inside ht
          exact ⟨i,by omega,yes⟩
      · refine ⟨N,fun t mem ht => ?_⟩
        rcases List.mem_cons.mp mem with rfl | inside
        · exact (occurs ht).elim
        · exact old t inside ht
  obtain ⟨N,all⟩ := bound g.observations
  refine ⟨N,fun k hk => ?_⟩
  obtain ⟨i,lt,yes⟩ := all _ (g.mem_observations _) ⟨k,rfl⟩
  exact ⟨i,by omega,yes⟩

/-- Tested on physical moves, full-core equality and actual signed balances,
independently of the period predictor and provisional grades. -/
def Directed (states : Nat → State B n) (moves : Nat → Move n) (sign : Ordering) : Prop :=
  ∀ i j, i < j → (states i).core = (states j).core →
    ((states j).resources.sub (states i).resources).compare .zero = sign ∧
      ∃ l, i ≤ l ∧ l < j ∧ moves l ≠ .pass

def verdict (sign : Ordering) : InfinitePass.Score :=
  (if sign = .lt then InfinitePass.Value.dead else InfinitePass.Value.alive).score

variable {g : Game B n} {root : Core B n} {states : Nat → State B n} {moves : Nat → Move n}

private theorem actual_record (path : ContinuingPlay.Follows g (State.initial root) moves states)
    {i k : Nat} (before : i < k) :
    (states k).history[i]? = some (records states moves i) := by
  simp [recorded path,List.getElem?_range before]

private theorem fallback (path : ContinuingPlay.Follows g (State.initial root) moves states)
    (ext : Resources) (judge : Judge B n) (idle : InfinitePass.Score) {sign : Ordering}
    (nz : sign ≠ .eq) (direction : Directed states moves sign) (k : Nat)
    (seen : ∃ i < k, (states i).core = (states k).core) :
    recentGrade ext judge idle (states k) = verdict sign := by
  cases h : lastReturn? (states k).core (states k).history with
  | none =>
    obtain ⟨i,lt,hit⟩ := seen
    exact ((lastReturn_none ..).mp h _ (List.mem_of_getElem? (actual_record path lt)) hit).elim
  | some pair =>
    obtain ⟨e,tail⟩ := pair
    obtain ⟨pre,split,core,_⟩ := lastReturn_sound _ _ _ _ h
    have len : k = pre.length + (tail.length+1) := by
      have l := congrArg List.length split
      simpa [recorded path] using l
    have start : pre.length < k := by omega
    have read := actual_record path start
    rw [split,List.getElem?_append_right (Nat.le_refl _)] at read
    have entry : e = records states moves pre.length := by simpa using read
    obtain ⟨drift,l,after,before,placed⟩ := direction pre.length k start (by rw [entry] at core; exact core)
    have archived := actual_record path before
    rw [split,List.getElem?_append_right after] at archived
    have mixed : ((e::tail).all (fun f => decide (f.move = .pass))) = false := by
      cases b : (e::tail).all (fun f => decide (f.move = .pass)) with
      | false => rfl
      | true =>
        have vote := List.all_eq_true.mp b _ (List.mem_of_getElem? archived)
        exact (placed (of_decide_eq_true vote)).elim
    rw [show (states pre.length).resources = e.resources by rw [entry]; rfl] at drift
    rw [recent_mixed_drift _ _ _ _ _ _ h mixed (drift ▸ nz),drift]
    rfl

private theorem observed (path : ContinuingPlay.Follows g (State.initial root) moves states)
    (ext : Resources) (judge : Judge B n) (idle : InfinitePass.Score) {sign : Ordering}
    (nz : sign ≠ .eq) (direction : Directed states moves sign) (k : Nat)
    (seen : ∃ i < k, (states i).core = (states k).core) :
    liveGrade ext judge idle (states k) = verdict sign := by
  let recAt := recordAt (states k)
  have backup := fallback path ext judge idle nz direction k seen
  have len : (states k).history.length = k := by simp [recorded path]
  unfold liveGrade
  simp only [len]
  cases hyp : guess (letter ∘ recAt) k with
  | none =>
    exact backup
  | some w =>
    by_cases done : w.size < k
    · simp only [done,↓reduceIte]
      let pure := passOnly (fun i => (recAt i).move) w
      let j := closeIndex w k pure
      have jcut : j < k := closed_before w k pure done
      have start : w.stem < k := by simp [Span.size,Span.period] at done; omega
      have pos : 0 < laps w k := Nat.div_pos (by simp [Span.size] at done; omega) (by simp [Span.period])
      have after : w.stem < j := by
        have nonempty := Nat.mul_pos pos (show 0 < w.period by simp [Span.period])
        cases b : pure <;> simp [j,closeIndex,b,Span.size,Span.period] at * <;> omega
      change (if (recAt j).core = (recAt w.stem).core then
        selectedScore ext judge pure (recAt w.stem) ⟨(recAt j).core,(recAt j).resources,(states k).history.take j⟩
        else recentGrade ext judge idle (states k)) = _
      have atJ : recAt j = records states moves j := get_record path jcut
      have atStem : recAt w.stem = records states moves w.stem := get_record path start
      rw [atJ,atStem]
      split
      · rename_i eq
        have cores : (states w.stem).core = (states j).core := eq.symm
        obtain ⟨cost,l,lo,hi,move⟩ := direction _ _ after cores
        have mixed : pure = false := by
          cases ph : pure with
          | false => rfl
          | true =>
            have js : j = w.size := by simp [j,closeIndex,ph]
            have within : l-w.stem < w.period := by rw [js] at hi; simp [Span.size] at hi; omega
            have vote := List.all_eq_true.mp ph (l-w.stem) (List.mem_range.mpr within)
            have idx : w.stem + (l-w.stem) = l := by omega
            simp only [idx] at vote
            have atL : recAt l = records states moves l := get_record path (by omega)
            rw [atL] at vote
            exact (move (of_decide_eq_true vote)).elim
        simp only [mixed,selectedScore,Bool.false_eq_true,↓reduceIte]
        unfold InfinitePass.repeatAt
        change (OutcomeScore.embed (match ((states j).resources.sub (states w.stem).resources).compare .zero with
          | .lt => .dead | .gt => .alive | .eq => .ko _ _)).score = verdict sign
        rw [cost]
        cases sign <;> first | rfl | contradiction
      · exact backup
    · simp only [done,↓reduceIte]; exact backup

/-- Even a nonperiodic stream of different cycles settles to the correct
extreme if every nonempty full-core return *along this stream* is mixed and
has the same nonzero signed resource change. -/
theorem all_returns_same_sign (path : ContinuingPlay.Follows g (State.initial root) moves states)
    (ext : Resources) (judge : Judge B n) (idle base : InfinitePass.Score) {sign : Ordering}
    (nz : sign ≠ .eq) (direction : Directed states moves sign) :
    ScoreLimit.play base (fun k => liveGrade ext judge idle (states k)) = ScoreLimit.point (verdict sign) := by
  apply ScoreLimit.stable
  obtain ⟨N,late⟩ := late_returns g states
  exact ⟨N,fun k hk => observed path ext judge idle nz direction k (late k hk)⟩

/-- Adding the turn correction to the pass balance makes it invariant on
individual pass steps, including when a previous ko ban clears. -/
private def passFrame (s : State B n) : Int × Int :=
  (s.resources.passes + (if s.core.turn = .defense then 1 else 0), s.resources.koThreats)

private theorem pass_preserves_frame {s t : State B n}
    (step : g.advanceContinuing s .pass = some (.next t)) : passFrame t = passFrame s := by
  cases term : g.terminal s.core.board with
  | some r => simp [Game.advanceContinuing, Game.boardAfter,term] at step
  | none =>
    simp [Game.advanceContinuing,Game.boardAfter,term] at step
    subst t
    cases side : s.core.turn <;> simp [passFrame,Core.resourceChange,Resources.add,Side.opponent,side] <;> omega

/-- Nonzero drift on an actual full-core return already certifies that some
board move was made: a closed sequence consisting only of passes costs zero. -/
theorem nonzero_implies_mixed (path : ContinuingPlay.Follows g (State.initial root) moves states)
    {i j : Nat} (before : i ≤ j) (same : (states i).core = (states j).core)
    (nonzero : ((states j).resources.sub (states i).resources).compare .zero ≠ .eq) :
    ∃ l, i ≤ l ∧ l < j ∧ moves l ≠ .pass := by
  apply Classical.byContradiction
  intro none
  have frameValue {t : Nat} (it : i ≤ t) (tj : t ≤ j) : passFrame (states t) = passFrame (states i) := by
    induction it with
    | refl => rfl
    | @step t it ih =>
      have move : moves t = .pass := Classical.byContradiction (fun no => none ⟨t,it,by omega,no⟩)
      have step := ContinuingPlay.follows_step path t
      rw [move] at step
      exact (pass_preserves_frame step).trans (ih (by omega))
  have h := frameValue before (Nat.le_refl j)
  have p := congrArg Prod.fst h
  have t := congrArg Prod.snd h
  simp only [passFrame,same] at p t
  exact nonzero (by simp [Resources.sub,Resources.compare,Resources.zero,show (states j).resources.passes =
    (states i).resources.passes by omega,t])

/-- It suffices to know the resource change of each closed segment, without
testing whether the player who loses that resource could have prevented it. -/
theorem one_sided (path : ContinuingPlay.Follows g (State.initial root) moves states)
    (ext : Resources) (judge : Judge B n) (idle base : InfinitePass.Score) {sign : Ordering}
    (nz : sign ≠ .eq) (cost : ∀ i j, i < j → (states i).core = (states j).core →
      ((states j).resources.sub (states i).resources).compare .zero = sign) :
    ScoreLimit.play base (fun k => liveGrade ext judge idle (states k)) = ScoreLimit.point (verdict sign) := by
  apply all_returns_same_sign path ext judge idle base nz
  intro i j ij core
  have h := cost i j ij core
  exact ⟨h,nonzero_implies_mixed path (Nat.le_of_lt ij) core (h ▸ nz)⟩

end Golver.GameModel.OneSidedRecurrence
