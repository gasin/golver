import ContinuingPlay
import PlayNormalization
import OutcomeScore

/-! Keeping a signed resource offset while following the same moves after a
physical return. A scored return below always refers to a *chosen* segment
of the common suffix; the histories may give different earlier first hits. -/
namespace Golver.GameModel.KoCycleCost

variable {B : Type} {n : Nat} [DecidableEq B]

/-- The right state has the signed resource gain of the extra lap. -/
def Shifted (d : Resources) (s t : State B n) : Prop :=
  t.core = s.core ∧ t.resources = s.resources.add d

/-- Both attempts are illegal, reach the same terminal, or stay at offset `d`. -/
def Agrees (d : Resources) : Option (AdvanceResult B n) → Option (AdvanceResult B n) → Prop
  | none, none => True
  | some (.done a), some (.done b) => a = b
  | some (.next s), some (.next t) => Shifted d s t
  | _, _ => False

private theorem step (g : Game B n) (m : Move n) {s t : State B n} {d : Resources}
    (h : Shifted d s t) : Agrees d (g.advanceContinuing s m) (g.advanceContinuing t m) := by
  rcases s with ⟨c,r,xs⟩
  rcases t with ⟨c',r',ys⟩
  change c' = c ∧ r' = r.add d at h
  obtain ⟨rfl,rfl⟩ := h
  cases b : g.boardAfter c' m with
  | none => simp [Game.advanceContinuing,b,Agrees]
  | some board =>
    cases w : g.terminal board <;>
      simp [Game.advanceContinuing,b,w,Agrees,Shifted,Resources.add] <;> omega

/-- Both histories admit the same moves and reach the same board terminals.
Every live state reached by the common suffix retains the initial offset. -/
theorem same_suffix (g : Game B n) (moves : Nat → Move n) {s t : State B n} {d : Resources}
    (h : Shifted d s t) (k : Nat) :
    Agrees d (ContinuingPlay.run g s moves k) (ContinuingPlay.run g t moves k) := by
  induction k with
  | zero =>
    simp only [ContinuingPlay.run,h.1]
    cases g.terminal s.core.board <;> simp [Agrees,h]
  | succ k ih =>
    cases a : ContinuingPlay.run g s moves k with
    | none =>
      cases b : ContinuingPlay.run g t moves k with
      | none => simp [ContinuingPlay.run,a,b,Agrees]
      | some y => cases y <;> simp [a,b,Agrees] at ih
    | some x =>
      cases b : ContinuingPlay.run g t moves k with
      | none => cases x <;> simp [a,b,Agrees] at ih
      | some y =>
        cases x <;> cases y <;> simp [a,b,Agrees] at ih <;>
          simp [ContinuingPlay.run,a,b,Agrees,ih]
        exact step g _ ih

private theorem int_offset (a d : Int) : compare (a + d) a = compare d 0 := by
  cases h : compare d 0 with
  | lt => apply Int.compare_eq_lt.mpr; have := Int.compare_eq_lt.mp h; omega
  | eq => apply Int.compare_eq_eq.mpr; have := Int.compare_eq_eq.mp h; omega
  | gt => apply Int.compare_eq_gt.mpr; have := Int.compare_eq_gt.mp h; omega

private theorem resource_offset (r d : Resources) :
    (r.add d).compare r = d.compare .zero := by
  simp [Resources.compare,Resources.add,Resources.zero,int_offset]

/-- Apply the existing mixed-return scorer to the chosen entry and closing
states of the same suffix. The closing state supplies the full consumption
history and its infinite-pass normalization. -/
def atReturn (external : Resources) (entry close : State B n) (move : Move n) :=
  InfinitePass.repeatAt external (PlayNormalization.canonical close)
    ⟨entry.core, entry.resources, move⟩

/-- A neutral scored segment stays neutral. For any nonzero resource shift,
the two Ko values compare by its sign even if their full pass/threat orders
differ. A nonneutral scored segment has the same Dead/Alive result on both
sides. These claims do not assume the chosen returns are the first ones. -/
theorem compare_return (external d : Resources) (nonzero : d.compare .zero ≠ .eq)
    {a b x y : State B n} (entry : Shifted d a b) (close : Shifted d x y) (m : Move n) :
    (atReturn external b y m).compare (atReturn external a x m) =
      if (x.resources.sub a.resources).compare .zero = .eq then d.compare .zero else .eq := by
  have net : y.resources.sub b.resources = x.resources.sub a.resources := by
    rw [entry.2,close.2]
    simp [Resources.add,Resources.sub]; omega
  have base : external.add b.resources = (external.add a.resources).add d := by
    rw [entry.2]
    simp [Resources.add,Int.add_assoc]
  unfold atReturn InfinitePass.repeatAt
  change (match (y.resources.sub b.resources).compare .zero with
    | .lt => InfinitePass.Value.dead | .gt => .alive | .eq => .ko (external.add b.resources) _).compare
    (match (x.resources.sub a.resources).compare .zero with
    | .lt => .dead | .gt => .alive | .eq => .ko (external.add a.resources) _) = _
  rw [net]
  cases branch : (x.resources.sub a.resources).compare .zero with
  | lt | gt => rfl
  | eq =>
    simp only [↓reduceIte, InfinitePass.Value.compare, base, resource_offset]
    cases sign : d.compare .zero <;> simp_all

/-- The bilateral permanent-wait formula preserves the same strict sign at
the same phase (including when only the ko-threat component differs). -/
theorem compare_mean (r d : Resources) (phase : Side)
    (left right : InfinitePass.TieBreak) (nonzero : d.compare .zero ≠ .eq) :
    (OutcomeScore.meanValue (r.add d) phase left).compare (OutcomeScore.meanValue r phase right) =
      d.compare .zero := by
  let base := { r with passes := OutcomeScore.meanPass r.passes phase }
  let offset := { d with passes := 2 * d.passes }
  have shifted : { r.add d with passes := OutcomeScore.meanPass (r.add d).passes phase } =
      base.add offset := by
    simp [base,offset,Resources.add,OutcomeScore.meanPass_translate]
  have doubled : compare (2 * d.passes) 0 = compare d.passes 0 := by
    cases h : compare d.passes 0 with
    | lt => apply Int.compare_eq_lt.mpr; have := Int.compare_eq_lt.mp h; omega
    | eq => apply Int.compare_eq_eq.mpr; have := Int.compare_eq_eq.mp h; omega
    | gt => apply Int.compare_eq_gt.mpr; have := Int.compare_eq_gt.mp h; omega
  have sign : offset.compare .zero = d.compare .zero := by
    simp [offset,Resources.zero,Resources.compare,doubled]
  simp only [OutcomeScore.meanValue, InfinitePass.Value.compare]
  rw [shifted, resource_offset base offset, sign]
  cases h : d.compare .zero <;> simp_all

/-- At the existing comparator, an extra block of net zero can help or hurt
depending on the suffix. These are pass-consumption lists, not consecutive
physical moves or a claim of reachability on one particular board. -/
theorem neutral_order_depends_on_suffix :
    let a := InfinitePass.PassConsumption.once .attack
    let d := InfinitePass.PassConsumption.once .defense
    let ko := fun ps => InfinitePass.Value.ko Resources.zero ⟨ps, []⟩
    (ko ([d,a] ++ [a,d])).compare (ko [a,d]) = .gt ∧
    (ko ([d,a] ++ [d,d,a,a])).compare (ko [d,d,a,a]) = .lt := by
  decide +kernel

end Golver.GameModel.KoCycleCost
