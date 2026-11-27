import HistoryArena
import PeriodObservation
import ScoreLimit
import ThresholdQuotient
import WaitCompile

/-! A proposed adjudication for continuing Go. Each fresh core gets one
ordered value. For every strict or weak test, exactly one side can enforce
the answer on the physical game. Tests may have different witnesses. -/
namespace Golver.GameModel.GeneralValuation

open ScoreLimit InfiniteBuchi BuchiReach
open InfinitePass (Score)

variable {X : Type u}

def Objective (base : Score) (observe : X → Score) (t : Test) (run : Nat → X) : Prop :=
  (play base (observe ∘ run)).meets t

private theorem wins_map {g : Arena X} {s x} {P Q : (Nat → X) → Prop}
    (f : ∀ run, P run → Q run) : Wins g s x P → Wins g s x Q := by
  rintro ⟨p,h⟩
  exact ⟨p, fun run root obey => f run (h run root obey)⟩

/-- A low test is a defender recurrence objective. A high test is defeated
by recurring violations. Both are determined even on the infinite graph of
real histories. The opposing strategies can be matched to rule out a tie. -/
theorem refutes_iff (g : Arena X) (base : Score) (observe : X → Score) (x : X) (t : Test) :
    Wins g .attack x (fun run => ¬Objective base observe t run) ↔
      ¬Wins g .defense x (Objective base observe t) := by
  classical
  constructor
  · rintro ⟨a,ha⟩ ⟨d,hd⟩
    obtain ⟨run,root,od,oa⟩ := matched g d a x
    exact ha run root oa (hd run root od)
  · intro no
    by_cases low : t.passes base
    · have obj (run : Nat → X) : Objective base observe t run ↔
          BuchiReach.Often (fun y => t.passes (observe y)) run := by
        simp [Objective,play,Accepts,low,ScoreLimit.Often,BuchiReach.Often]
      have lost := (InfiniteBuchi.refutes_for g .defense (fun y => t.passes (observe y)) x).mpr
        (fun win => no (wins_map (fun run => (obj run).mpr) win))
      apply wins_map (P := EventuallyAvoids (fun y => t.passes (observe y))) _ lost
      intro run avoid reached
      exact (not_often_iff.mpr avoid) ((obj run).mp reached)
    · let bad (y : X) := ¬t.passes (observe y)
      have obj (run : Nat → X) : Objective base observe t run ↔ EventuallyAvoids bad run := by
        simp [Objective,play,Accepts,low,EventuallyAvoids,bad,Eventually]
      rcases determined_for g .attack bad x with attacks | avoids
      · apply wins_map _ attacks
        intro run often met
        obtain ⟨k,h⟩ := (obj run).mp met
        obtain ⟨j,late,hit⟩ := often k
        exact h j late hit
      · exact (no (wins_map (fun run => (obj run).mpr) avoids)).elim

def rank (g : Arena X) (base : Score) (obs : X → Score) (x : X) : Rank where
  meets t := Wins g .defense x (Objective base obs t)
  down a b easy := wins_map (fun run => (play base (obs ∘ run)).down a b easy)

theorem rank_bounds (g : Arena X) (base : Score) (obs : X → Score) (x : X) :
    point InfinitePass.Value.dead.score ≤ rank g base obs x ∧
    rank g base obs x ≤ point InfinitePass.Value.alive.score := by
  let d := fromHistory g (fun _ y => (g.next y).head (g.live y)) (fun _ y => List.head_mem (g.live y))
  constructor
  · intro t yes
    exact ⟨d,fun run _ _ => (play_bounds base (obs ∘ run)).1 t yes⟩
  · rintro t ⟨p,hp⟩
    obtain ⟨run,root,obeys,_⟩ := matched g p d x
    exact (play_bounds base (obs ∘ run)).2 t (hp run root obeys)

/-- A finite summary need only work for this particular comparison. For
tests satisfied at baseline, defence needs visits to the passing set. -/
theorem test_with_lower_summary (g : Arena X) (base : Score) (obs : X → Score)
    (x : X) (t : Test) (low : t.passes base)
    (summary : ThresholdQuotient.Summary g .defense (fun y => t.passes (obs y)) n) :
    (rank g base obs x).meets t ↔ ThresholdQuotient.decideTarget summary x = true := by
  rw [ThresholdQuotient.decideTarget_iff]
  have eq : Objective base obs t = BuchiReach.Often (fun y => t.passes (obs y)) := by
    funext run
    simp [Objective,play,Accepts,low,ScoreLimit.Often,BuchiReach.Often]
  change Wins g .defense x _ ↔ _
  rw [eq]

/-- For tests above baseline, recurring *failures* are the attacker's
objective. A certified finite check on those failures is enough. -/
theorem test_with_upper_summary (g : Arena X) (base : Score) (obs : X → Score)
    (x : X) (t : Test) (high : ¬t.passes base)
    (summary : ThresholdQuotient.Summary g .attack (fun y => ¬t.passes (obs y)) n) :
    (rank g base obs x).meets t ↔ ThresholdQuotient.decideTarget summary x = false := by
  classical
  have eq : Objective base obs t = EventuallyAvoids (fun y => ¬t.passes (obs y)) := by
    funext run
    simp [Objective,play,Accepts,high,EventuallyAvoids,Eventually]
  change Wins g .defense x _ ↔ _
  rw [eq]
  exact (InfiniteBuchi.refutes_for g .attack _ x).trans
    (by rw [← ThresholdQuotient.decideTarget_iff summary]; cases ThresholdQuotient.decideTarget summary x <;> decide)

/-- End-to-end physical claim. At all fresh starts it specifies which player
can meet or refute *each* test by actual legal play after arbitrary revisits. -/
def Physical (g : Game B n) [DecidableEq B] (initial : State B n) (side : Side)
    (objective : (Nat → HistoryArena.Node B n) → Prop) : Prop :=
  ∃ p : Machine (HistoryArena.arena g), ∀ moves, ContinuingPlay.Legal g initial moves →
    ∀ run, (∀ i, ContinuingPlay.run g initial moves i = some (run i)) →
      HistoryArena.MachineObeys g side p moves run → objective run

private theorem physical_iff (g : Game B n) [DecidableEq B] (initial : State B n) (side : Side)
    (objective : (Nat → HistoryArena.Node B n) → Prop) :
    Physical g initial side objective ↔ Wins (HistoryArena.arena g) side (HistoryArena.initial g initial) objective := by
  constructor <;> rintro ⟨p,h⟩
  · exact ⟨p,(HistoryArena.machine_guarantee_iff g initial side p objective).mpr h⟩
  · exact ⟨p,(HistoryArena.machine_guarantee_iff g initial side p objective).mp h⟩

def Satisfies (g : Game B n) [DecidableEq B] (base : Score) (obs : HistoryArena.Node B n → Score)
    (V : Core B n → Rank) : Prop :=
  ∀ c t, let s := State.initial c
         let P := Objective base obs t
         ((V c).meets t ↔ Physical g s .defense P) ∧
         (¬(V c).meets t ↔ Physical g s .attack (fun run => ¬P run))

/-- Existence and uniqueness under the proposed whole-lap, neutral-baseline
rule. No fixed bound is imposed on time, resources or memory. -/
theorem exists_unique_initial [DecidableEq B] (g : Game B n) (external : Resources)
    (wait : PeriodObservation.Judge B n) (base : Score) :
    let obs := PeriodObservation.grade external wait base
    ∃ V, Satisfies g base obs V ∧ ∀ W, Satisfies g base obs W → W = V := by
  intro obs
  let hg := HistoryArena.arena g
  let V c := rank hg base obs (HistoryArena.initial g (State.initial c))
  have hv : Satisfies g base obs V := by
    intro c t
    dsimp only
    constructor
    · exact (physical_iff g (State.initial c) .defense _).symm
    · exact (refutes_iff hg base obs _ t).symm.trans (physical_iff g (State.initial c) .attack _).symm
  refine ⟨V,hv,fun W hw => ?_⟩
  funext c
  exact Rank.ext (fun t => ((hw c t).1).trans ((hv c t).1).symm)

/-- No local resource has yet been spent at the fresh starting point. -/
def baseline (external : Resources) : Score :=
  (OutcomeScore.embed (.ko external ⟨[],[]⟩)).score

/-- Instantiate the previous bilateral pure-wait judge unchanged. A fixed
total ruling on its outstanding cases is an explicit part of the rules. -/
theorem unique_with_bilateral_wait [DecidableEq B] (g : Game B n)
    (changes : ∀ b, WaitBoard.PlacingChanges g b) (external : Resources)
    (fallback : PeriodObservation.Judge B n) :
    let base := baseline external
    let obs := PeriodObservation.grade external (WaitCompile.bilateralAt g changes external fallback) base
    ∃ V, Satisfies g base obs V ∧ ∀ W, Satisfies g base obs W → W = V :=
  exists_unique_initial g external (WaitCompile.bilateralAt g changes external fallback) _

/-- A board result freezes the play's original score, regardless of the
number and ordering of previous cycles. -/
theorem board_ending [DecidableEq B] (g : Game B n) (s : State B n)
    (external : Resources) (wait : PeriodObservation.Judge B n) (base : Score)
    (moves : Nat → Move n) (run : Nat → HistoryArena.Node B n)
    (seen : ∀ i, ContinuingPlay.run g s moves i = some (run i))
    (r : BoardResult) (k : Nat) (hit : run k = .done r) :
    play base (PeriodObservation.grade external wait base ∘ run) =
      point (OutcomeScore.embed (.ofBoardResult r)).score := by
  apply stable
  refine ⟨k,fun j late => ?_⟩
  have done : ContinuingPlay.run g s moves j = some (.done r) := by
    induction late with
    | refl => rw [seen,hit]
    | step _ ih => simp [ContinuingPlay.run,ih]
  change PeriodObservation.grade external wait base (run j) = _
  rw [Option.some.inj ((seen j).symm.trans done)]
  rfl

/-- For a truly periodic tail, all provisional guesses before identifying
its true period disappear from the score. The entire *move* history before
that period remains in each actual mixed-cycle score. -/
theorem periodic_rank [DecidableEq B] (g : Game B n) (root : Core B n)
    (external : Resources) (wait : PeriodObservation.Judge B n) (base : Score)
    (states : Nat → State B n) (moves : Nat → Move n)
    (path : ContinuingPlay.Follows g (State.initial root) moves states)
    (periodic : ∃ w, Golver.PeriodLearner.Exact (PeriodObservation.trace states moves) w) :
    ∃ w, Golver.PeriodLearner.Least (PeriodObservation.trace states moves) w ∧
      play base (fun k => PeriodObservation.liveGrade external wait base (states k)) =
      play base (PeriodObservation.physicalScore external wait states moves w) := by
  obtain ⟨w,least,k,same⟩ := PeriodObservation.physical_stabilizes g root external wait base states moves path periodic
  exact ⟨w,least,eventual_congr base ⟨k,same⟩⟩

end Golver.GameModel.GeneralValuation
