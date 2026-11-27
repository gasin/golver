import PeriodLearner
import ContinuingPlay
import PlayNormalization
import OutcomeScore

/-! A finite observation of a live Go history. The periodic hypothesis sees
only cores and moves. The jury reads the actual archived resources and
chronological moves through the last completed lap. -/
namespace Golver.GameModel.PeriodObservation

open Golver.PeriodLearner
variable {B : Type} {n : Nat} [DecidableEq B]
abbrev Judge (B : Type) (n : Nat) := InfinitePass.State B n → InfinitePass.Value
abbrev Letter (B : Type) (n : Nat) := Core B n × Move n
local notation "E" => HistoryEntry B n

def letter (e : E) : Letter B n := (e.core,e.move)

/-- Only entries of index strictly less than history.length can be used to
cast a vote, including the archived closing position. -/
def recordAt (s : State B n) (i : Nat) : E :=
  s.history[i]?.getD ⟨s.core,s.resources,.pass⟩

def passOnly (moves : Nat → Move n) (w : Span) : Bool :=
  (List.range w.period).all fun j => decide (moves (w.stem+j) = .pass)

def laps (w : Span) (cut : Nat) := (cut - (w.stem+1)) / w.period

/-- The closing observation needs a recorded departure. With cut letters
indices 0 through cut-1 are available. A permanent pass tail is anchored once. -/
def closeIndex (w : Span) (cut : Nat) (pure : Bool) :=
  if pure then w.size else w.stem + laps w cut * w.period

theorem closed_before (w : Span) (cut : Nat) (pure : Bool) (seen : w.size < cut) :
    closeIndex w cut pure < cut := by
  have pos : 0 < w.period := by simp [Span.period]
  have bound := Nat.div_mul_le_self (cut-(w.stem+1)) w.period
  cases pure <;> simp [closeIndex,laps,Span.size] at * <;> omega

def selectedScore (external : Resources) (judge : Judge B n) (pure : Bool)
    (entry : E) (closed : State B n) : InfinitePass.Score :=
  if pure then (judge (PlayNormalization.permanent closed)).score
  else (OutcomeScore.embed (InfinitePass.repeatAt external (PlayNormalization.canonical closed) entry)).score

/-- The latest departure from the current full core, with the remaining
actual history in chronological order. Searching the tail first ensures that
all later departures differ in at least one component of the core. -/
def lastReturn? (c : Core B n) : List E → Option (E × List E)
  | [] => none
  | e :: es =>
    match lastReturn? c es with
    | some hit => some hit
    | none => if e.core = c then some (e,es) else none

theorem lastReturn_none (c : Core B n) (xs : List E) :
    lastReturn? c xs = none ↔ ∀ e ∈ xs, e.core ≠ c := by
  induction xs with
  | nil => simp [lastReturn?]
  | cons a xs ih =>
    cases h : lastReturn? c xs with
    | none =>
      have miss := ih.mp h
      by_cases eq : a.core = c <;> simp [lastReturn?,h,eq] <;> exact miss
    | some hit =>
      have found : ¬ ∀ e ∈ xs, e.core ≠ c := fun all => by have contra := ih.mpr all; simp [h] at contra
      simp [lastReturn?,h,found]

/-- A hit always starts at the true core, and there is no later occurrence
in the archived history. The returned suffix retains the true entry balance,
all charged moves and the original chronology. -/
theorem lastReturn_sound (c : Core B n) (xs : List E) (e : E) (tail : List E)
    (hit : lastReturn? c xs = some (e,tail)) :
    ∃ prior, xs = prior ++ (e :: tail) ∧ e.core = c ∧ (∀ a ∈ tail, a.core ≠ c) := by
  induction xs with
  | nil => simp [lastReturn?] at hit
  | cons a xs ih =>
    cases h : lastReturn? c xs with
    | none =>
      by_cases eq : a.core = c
      · simp [lastReturn?,h,eq] at hit
        obtain ⟨rfl,rfl⟩ := hit
        exact ⟨[],rfl,eq,(lastReturn_none ..).mp h⟩
      · simp [lastReturn?,h,eq] at hit
    | some found =>
      simp only [lastReturn?,h,Option.some.injEq] at hit
      subst found
      obtain ⟨before,hist,core,later⟩ := ih h
      exact ⟨a::before,by simp [hist],core,later⟩

def recentGrade (external : Resources) (judge : Judge B n) (idle : InfinitePass.Score)
    (s : State B n) : InfinitePass.Score :=
  match lastReturn? s.core s.history with
  | none => idle
  | some (entry,tail) =>
    selectedScore external judge ((entry :: tail).all fun e => decide (e.move = .pass)) entry s

/-- Every provisional grade with a witnessed mixed recent return and nonzero
drift agrees with the sign of the *actual* resource change over that suffix. -/
theorem recent_mixed_drift (external : Resources) (judge : Judge B n) (idle : InfinitePass.Score)
    (s : State B n) (e : E) (tail : List E) (hit : lastReturn? s.core s.history = some (e,tail))
    (mixed : ((e :: tail).all fun f => decide (f.move = .pass)) = false)
    (nonzero : (s.resources.sub e.resources).compare .zero ≠ .eq) :
    recentGrade external judge idle s =
      (if (s.resources.sub e.resources).compare .zero = .lt then InfinitePass.Value.dead
       else InfinitePass.Value.alive).score := by
  simp only [recentGrade,hit,mixed,selectedScore,Bool.false_eq_true,↓reduceIte]
  unfold InfinitePass.repeatAt
  change (OutcomeScore.embed
    (match (s.resources.sub e.resources).compare .zero with
      | .lt => .dead | .gt => .alive | .eq => .ko _ _)).score = _
  cases h : (s.resources.sub e.resources).compare .zero <;> first | rfl | contradiction

/-- A confirmed candidate takes precedence. An unobserved or mismatching
predicted closure falls back to the most recent return actually witnessed;
only a current core never visited earlier receives the temporary grade. -/
def liveGrade (external : Resources) (judge : Judge B n) (idle : InfinitePass.Score)
    (s : State B n) : InfinitePass.Score :=
  let cut := s.history.length
  let recAt := recordAt s
  let recent := fun _ : Unit => recentGrade external judge idle s
  match guess (letter ∘ recAt) cut with
  | none => recent ()
  | some w =>
    if w.size < cut then
      let pure := passOnly (fun i => (recAt i).move) w
      let j := closeIndex w cut pure
      let a := recAt w.stem
      let b := recAt j
      if b.core = a.core then
        selectedScore external judge pure a ⟨b.core,b.resources,s.history.take j⟩
      else recent ()
    else recent ()

def grade (external : Resources) (judge : Judge B n) (idle : InfinitePass.Score) :
    AdvanceResult B n → InfinitePass.Score
  | .done r => (OutcomeScore.embed (.ofBoardResult r)).score
  | .next s => liveGrade external judge idle s

def records (states : Nat → State B n) (moves : Nat → Move n) (i : Nat) : E :=
  ⟨(states i).core,(states i).resources,moves i⟩

def trace (states : Nat → State B n) (moves : Nat → Move n) (i : Nat) : Letter B n :=
  ((states i).core,moves i)

private theorem step_history (g : Game B n) {s t : State B n} {m : Move n}
    (ok : g.advanceContinuing s m = some (.next t)) :
    t.history = s.history ++ [⟨s.core,s.resources,m⟩] := by
  cases hb : g.boardAfter s.core m with
  | none => simp [Game.advanceContinuing,hb] at ok
  | some b =>
    cases ht : g.terminal b with
    | some v => simp [Game.advanceContinuing,hb,ht] at ok
    | none => simp [Game.advanceContinuing,hb,ht] at ok; cases ok; rfl

theorem recorded {g : Game B n} {root : Core B n} {states : Nat → State B n} {moves}
    (path : ContinuingPlay.Follows g (State.initial root) moves states) (k : Nat) :
    (states k).history = (List.range k).map (records states moves) := by
  induction k with
  | zero =>
    have h := path 0
    cases hr : g.terminal root.board <;> simp [ContinuingPlay.run,State.initial,hr] at h
    rw [← h]; rfl
  | succ k ih =>
    rw [step_history g (ContinuingPlay.follows_step path k),ih,List.range_succ,List.map_append]
    rfl

theorem get_record {g : Game B n} {root : Core B n} {states : Nat → State B n} {moves}
    (path : ContinuingPlay.Follows g (State.initial root) moves states) {i cut : Nat} (lt : i < cut) :
    recordAt (states cut) i = records states moves i := by
  simp [recordAt,recorded path,List.getElem?_range lt]

theorem take_record {g : Game B n} {root : Core B n} {states : Nat → State B n} {moves}
    (path : ContinuingPlay.Follows g (State.initial root) moves states) {j k} (le : j ≤ k) :
    (states k).history.take j = (states j).history := by
  simp only [recorded path,← List.map_take,List.take_range]
  rw [Nat.min_eq_left le]

private theorem cycle_returns {x : Nat → α} {w : Span} (exactTail : Exact x w) (l : Nat) :
    x (w.stem+l*w.period) = x w.stem := by
  induction l with
  | zero => simp
  | succ l ih =>
    rw [Nat.succ_mul,← Nat.add_assoc,←exactTail _ (by omega),ih]

/-- The intended score if the exact physical period and its onset were known.
For mixed cycles it still depends on how many laps have actually elapsed. -/
def physicalScore (external : Resources) (judge : Judge B n) (states : Nat → State B n)
    (moves : Nat → Move n) (w : Span) (cut : Nat) : InfinitePass.Score :=
  let pure := passOnly moves w
  selectedScore external judge pure (records states moves w.stem) (states (closeIndex w cut pure))

theorem pure_is_permanent (external : Resources) (judge : Judge B n) (states : Nat → State B n)
    (moves : Nat → Move n) (w : Span) (allPass : passOnly moves w = true) (k : Nat) :
    physicalScore external judge states moves w k = (judge (PlayNormalization.permanent (states w.size))).score := by
  simp [physicalScore,allPass,closeIndex,selectedScore]

/-- The first whole-lap comparison, including in a neutral Ko, uses exactly
the original mixed-return scorer with the true archived entry and closing history. -/
theorem first_mixed_score (external : Resources) (judge : Judge B n) (states : Nat → State B n)
    (moves : Nat → Move n) (w : Span) (mixed : passOnly moves w = false) :
    physicalScore external judge states moves w (w.size+1) =
      (OutcomeScore.embed (InfinitePass.repeatAt external (PlayNormalization.canonical (states w.size))
        (records states moves w.stem))).score := by
  have one : laps w (w.size+1) = 1 := by
    have cancel : w.size+1-(w.stem+1) = w.period := by simp [Span.size]
    simp [laps,cancel,Nat.div_self (show 0 < w.period by simp [Span.period])]
  simp only [physicalScore,mixed,closeIndex,Bool.false_eq_true,↓reduceIte,one,Nat.one_mul,selectedScore]
  rfl

/-- Actual legal nonterminal play with any eventually periodic core/move
trace. Subsequent votes coincide with the physical scorer at its canonical
earliest onset and shortest period, with no first-revisit guard. -/
theorem physical_stabilizes (g : Game B n) (root : Core B n) (external : Resources)
    (judge : Judge B n) (idle : InfinitePass.Score) (states : Nat → State B n) (moves : Nat → Move n)
    (path : ContinuingPlay.Follows g (State.initial root) moves states)
    (periodic : ∃ w, Exact (trace states moves) w) :
    ∃ w, Least (trace states moves) w ∧ ∃ n₀, ∀ k, n₀ ≤ k →
      liveGrade external judge idle (states k) = physicalScore external judge states moves w k := by
  obtain ⟨w,hw,N,stable⟩ := stabilizes _ periodic
  refine ⟨w,hw,max N (w.size+1),fun k hk => ?_⟩
  have seen : w.size < k := by omega
  have start : w.stem < k := by simp [Span.size,Span.period] at seen; omega
  have len : (states k).history.length = k := by simp [recorded path]
  have agree (i) (hi : i < k) :
      (letter ∘ recordAt (states k)) i = trace states moves i := by
    simp [Function.comp_apply,get_record path hi,trace,records,letter]
  have hguess := (guess_only_prefix _ _ k agree).trans (stable k (by omega))
  have pure : passOnly (fun i => (recordAt (states k) i).move) w = passOnly moves w := by
    unfold passOnly
    apply Bool.eq_iff_iff.mpr
    simp only [List.all_eq_true,List.mem_range,decide_eq_true_eq]
    have eq (i) (hi : i < w.period) : (recordAt (states k) (w.stem+i)).move = moves (w.stem+i) := by
      rw [get_record path (by simp [Span.size] at seen; omega)]; rfl
    constructor <;> intro h i hi <;> simpa [eq i hi] using h i hi
  let p := passOnly moves w
  let j := closeIndex w k p
  have hj : j < k := closed_before w k p seen
  have same : (states j).core = (states w.stem).core := by
    apply congrArg Prod.fst (a₁ := trace states moves j) (a₂ := trace states moves w.stem)
    cases h : p with
    | false => simpa [j,closeIndex,h] using cycle_returns hw.1 (laps w k)
    | true =>
      simpa [j,h,closeIndex,Span.size] using (hw.1 w.stem (Nat.le_refl _)).symm
  unfold liveGrade physicalScore
  simp only [len,hguess,seen,↓reduceIte,pure]
  change (if (recordAt (states k) j).core = (recordAt (states k) w.stem).core then _ else _) = _
  rw [get_record path hj,get_record path start]
  change (if (states j).core = (states w.stem).core then
    selectedScore external judge p _ ⟨(states j).core,(states j).resources,(states k).history.take j⟩ else recentGrade external judge idle (states k)) =
    selectedScore external judge p _ (states j)
  rw [ite_eq_left same, take_record path (Nat.le_of_lt hj)]

private theorem step_resources (g : Game B n) {s t : State B n} {m : Move n}
    (ok : g.advanceContinuing s m = some (.next t)) :
    t.resources = s.resources.add (s.core.resourceChange m) := by
  cases hb : g.boardAfter s.core m with
  | none => simp [Game.advanceContinuing,hb] at ok
  | some b =>
    cases ht : g.terminal b with
    | some v => simp [Game.advanceContinuing,hb,ht] at ok
    | none => simp [Game.advanceContinuing,hb,ht] at ok; cases ok; rfl

def drift (states : Nat → State B n) (w : Span) (l : Nat) : Resources :=
  (states (w.stem+l*w.period)).resources.sub (states w.stem).resources

/-- On an exact core/move period the signed balance accumulated through
l complete laps is l times the balance of one lap, in both coordinates. -/
theorem drift_laps {g : Game B n} {initial : State B n} {states : Nat → State B n}
    {moves} {w : Span} (path : ContinuingPlay.Follows g initial moves states)
    (periodic : Exact (trace states moves) w) (l : Nat) :
    drift states w l = ⟨(l:Int)*(drift states w 1).passes,
                         (l:Int)*(drift states w 1).koThreats⟩ := by
  let delta i := (states (i+w.period)).resources.sub (states i).resources
  have step (i) := step_resources g (ContinuingPlay.follows_step path i)
  have constant (t) : delta (w.stem+t) = delta w.stem := by
    induction t with
    | zero => simp
    | succ t ih =>
      rw [← ih]
      let i := w.stem + t
      have recur := periodic i (by simp [i])
      have c := congrArg Prod.fst recur
      have m := congrArg Prod.snd recur
      change (states i).core = (states (i+w.period)).core at c
      change moves i = moves (i+w.period) at m
      change (states ((i+1)+w.period)).resources.sub (states (i+1)).resources = _
      rw [show i+1+w.period=i+w.period+1 by omega, step (i+w.period), step i, c, m]
      dsimp [delta,Resources.sub,Resources.add,i]
      congr 1 <;> omega
  induction l with
  | zero => simp [drift,Resources.sub]
  | succ l ih =>
    let i := w.stem+l*w.period
    have seg := constant (l*w.period)
    have dp := congrArg Resources.passes seg
    have dk := congrArg Resources.koThreats seg
    have ip := congrArg Resources.passes ih
    have ik := congrArg Resources.koThreats ih
    simp only [delta,drift,Resources.sub,Nat.one_mul] at dp dk ip ik ⊢
    simp only [Nat.succ_mul, ← Nat.add_assoc, Int.natCast_succ, Int.add_mul,Int.one_mul]
    congr 1 <;> omega

private theorem compare_mul (l : Nat) (pos : 0 < l) (x : Int) :
    compare ((l:Int)*x) 0 = compare x 0 := by
  have lp : (0:Int) < (l:Int) := by omega
  cases h : compare x 0 with
  | lt => exact Int.compare_eq_lt.mpr (Int.mul_neg_of_pos_of_neg lp (Int.compare_eq_lt.mp h))
  | eq => simp [Int.compare_eq_eq.mp h]
  | gt => exact Int.compare_eq_gt.mpr (Int.mul_pos lp (Int.compare_eq_gt.mp h))

theorem drift_sign {g : Game B n} {initial : State B n} {states : Nat → State B n}
    {moves} {w : Span} (path : ContinuingPlay.Follows g initial moves states)
    (periodic : Exact (trace states moves) w) (l : Nat) (pos : 0 < l) :
    (drift states w l).compare .zero = (drift states w 1).compare .zero := by
  rw [drift_laps path periodic l]
  simp [Resources.compare, Resources.zero, compare_mul l pos]

/-- The provisional score for a mixed periodic tail of nonzero drift agrees
with the original single-cycle Dead/Alive assessment at every completed lap. -/
theorem nonzero_mixed_agrees {g : Game B n} {initial : State B n} {states : Nat → State B n}
    {moves} {w : Span} (path : ContinuingPlay.Follows g initial moves states)
    (periodic : Exact (trace states moves) w) (mixed : passOnly moves w = false)
    (nonzero : (drift states w 1).compare .zero ≠ .eq)
    (external : Resources) (judge : Judge B n) (k : Nat) (seen : w.size < k) :
    physicalScore external judge states moves w k =
      selectedScore external judge false (records states moves w.stem) (states w.size) := by
  have pos : 0 < laps w k := Nat.div_pos (by simp [Span.size] at seen; omega) (by simp [Span.period])
  have eq := drift_sign path periodic _ pos
  simp only [physicalScore,mixed,closeIndex,selectedScore,Bool.false_eq_true,↓reduceIte]
  unfold InfinitePass.repeatAt
  change (OutcomeScore.embed
    (match (drift states w (laps w k)).compare .zero with
      | .lt => .dead | .gt => .alive | .eq => .ko _ _)).score = _
  rw [eq]
  have one : (states w.size).resources.sub (states w.stem).resources = drift states w 1 := by
    simp [drift,Span.size]
  change _ = (OutcomeScore.embed
    (match ((states w.size).resources.sub (states w.stem).resources).compare .zero with
      | .lt => .dead | .gt => .alive | .eq => .ko _ _)).score
  rw [one]
  cases h : (drift states w 1).compare .zero <;> first | rfl | contradiction

end Golver.GameModel.PeriodObservation
