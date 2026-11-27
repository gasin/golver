import OrderedPlay

namespace Golver.GameModel.PlayContinuation

open PhysicalPlay OrderedPlay
variable {B : Type} {n : Nat} [DecidableEq B]

/-- Observe a frame under the tentative assumption that a live state will keep
passing. This observer is used only on an already proved stable tail. -/
private def observePay (external : Resources) (judge : Adjudication B n) :
    Frame B n → Option InfinitePass.Score
  | .illegal => none
  | .stopped e => some (payoff external judge e.ending)
  | .live s => some ((judge (PlayNormalization.permanent s)).score)

private theorem stable_run {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    {s t : State B n} {m : Nat → Move n} {j idx : Nat}
    (tail : CleanTail g s m j) (afterStart : j ≤ idx) (live : run g s m idx = .live t)
    (steps : Nat) :
    run g s m (idx + steps) = .live (WaitBoard.followPasses t steps) := by
  induction steps with
  | zero => exact live
  | succ i ih =>
    obtain ⟨p, _, _⟩ := tail (idx+i) (by omega)
    obtain ⟨u, hu, _⟩ := (tail (idx+(i+1)) (by omega)).2
    have stepAt := hu
    change run g s m ((idx+i)+1) = .live u at stepAt
    rw [run, ih, p] at stepAt
    rw [pass_is_passed changes (step_live stepAt).1] at hu
    exact hu

/-- Every actual ending agrees with the observation on all sufficiently late
frames, whether they are frozen finite endings or later phases of the last wait. -/
private theorem eventually_observed {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n)
    {s : State B n} {m : Nat → Move n} {z : Ending B n} (endOf : Ends g s m z) :
    ∃ i, ∀ t, i ≤ t → observePay external judge (run g s m t) = some (payoff external judge z) := by
  cases endOf with
  | @finite i e reached =>
    exact ⟨i, fun _ later => by rw [stopped_persists reached later]; rfl⟩
  | @permanent j u tail least sampled =>
    have ended := Ends.permanent tail least sampled
    obtain ⟨_, a, _, clean, _, eq⟩ := permanent_pair changes ended
    have active : PlayNormalization.Active u := eq ▸ PlayNormalization.active_after_pair clean
    refine ⟨j+2, fun t later => ?_⟩
    have atTime := stable_run changes tail (by omega : j ≤ j+2) sampled (t - (j+2))
    rw [Nat.add_sub_of_le later] at atTime
    rw [atTime]
    change some ((judge (PlayNormalization.permanent _)).score) =
      some ((judge (PlayNormalization.permanent u)).score)
    rw [(PlayNormalization.permanent_after_passes active _).2]

theorem legal_from_live {g : Game B n} {s t : State B n} {m : Nat → Move n} {k : Nat}
    (live : run g s m k = .live t) (legal : Legal g s m) :
    Legal g t (fun i => m (k+i)) := by
  intro i
  rw [run_from_live live]
  exact legal _

/-- Retaining the full physical history and using the same external resources
and adjudication gives the very same score from any reached live state. This
also applies when restarting on the opposite phase of a permanent wait. -/
theorem score_from_live {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n)
    {s t : State B n} (p : {m : Nat → Move n // Legal g s m}) {k : Nat}
    (live : run g s p.val k = .live t) :
    score g changes external judge s p =
      score g changes external judge t
        ⟨fun i => p.val (k+i), legal_from_live live p.property⟩ := by
  let suffix : {m : Nat → Move n // Legal g t m} :=
    ⟨fun i => p.val (k+i), legal_from_live live p.property⟩
  obtain ⟨u, eu, hu⟩ := (hasScore_iff g changes external judge s p _).2 rfl
  obtain ⟨v, ev, hv⟩ := (hasScore_iff g changes external judge t suffix _).2 rfl
  obtain ⟨i, afterI⟩ := eventually_observed changes external judge eu
  obtain ⟨j, afterJ⟩ := eventually_observed changes external judge ev
  have late₁ := afterI (k+max i j) (by omega)
  have late₂ := afterJ (max i j) (by omega)
  change observePay _ _ (run g t (fun ix => p.val (k+ix)) (max i j)) = _ at late₂
  rw [run_from_live live, late₁] at late₂
  exact hu ▸ hv ▸ Option.some.inj late₂

private theorem run_prefix {g : Game B n} {s : State B n} {l r : Nat → Move n} {i : Nat}
    (eq : ∀ j, j < i → l j = r j) : run g s l i = run g s r i := by
  induction i with
  | zero => rfl
  | succ i ih =>
    simp only [run, eq i (by omega), ih (fun j lt => eq j (by omega))]

private theorem no_illegal_before_live {g : Game B n} {s t : State B n}
    {m : Nat → Move n} {i k : Nat} (le : i ≤ k) (live : run g s m k = .live t) :
    run g s m i ≠ .illegal := by
  intro bad
  have later (d : Nat) : run g s m (i+d) = .illegal := by
    induction d with
    | zero => exact bad
    | succ d ih =>
      change step g (m (i+d)) (run g s m (i+d)) = .illegal
      rw [ih]; rfl
  have h := later (k-i)
  rw [Nat.add_sub_of_le le, live] at h
  contradiction

/-- Each rank achievable from the reached state can be realized from the
original state by keeping the prefix that reached it and splicing in the new
continuation. No prior suffix or optimal choice is presupposed. -/
theorem attainable_from_live {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n)
    {s t : State B n} {m : Nat → Move n} {k : Nat} (live : run g s m k = .live t)
    (q : Attainable g external judge t) :
    ∃ l, (∀ i, i < k → l i = m i) ∧ Legal g s l ∧ HasScore g external judge s l q.val := by
  obtain ⟨suffix, valid, scored⟩ := q.property
  let combined := fun i => if i < k then m i else suffix (i-k)
  have prefixMoves (i) (lt : i < k) : combined i = m i := by simp [combined, lt]
  have rest : (fun i => combined (k+i)) = suffix := by
    funext i
    simp [combined, show ¬ k+i < k by omega]
  have prefixFrame (i) (le : i ≤ k) : run g s combined i = run g s m i :=
    run_prefix (fun j lt => prefixMoves j (by omega))
  have atK : run g s combined k = .live t := (prefixFrame k (by omega)).trans live
  have permitted : Legal g s combined := by
    intro i
    by_cases before : i ≤ k
    · rw [prefixFrame _ before]
      exact no_illegal_before_live before live
    · have tailFrame := run_from_live atK (i-k)
      rw [rest, Nat.add_sub_of_le (by omega)] at tailFrame
      rw [← tailFrame]
      exact valid _
  refine ⟨combined, prefixMoves, permitted, (hasScore_iff g changes external judge s
    ⟨combined, permitted⟩ _).2 ?_⟩
  rw [score_from_live changes external judge ⟨combined, permitted⟩ atK]
  have same : (⟨_, legal_from_live atK permitted⟩ : { f : Nat → Move n // Legal g t f}) =
      ⟨suffix, valid⟩ := Subtype.ext rest
  rw [same]
  exact (hasScore_iff _ changes _ _ _ ⟨_, valid⟩ _).1 scored

/-- Set membership for the outcome classes at a full state. -/
def CanAttain (g : Game B n) (external : Resources) (judge : Adjudication B n)
    (s : State B n) (q : InfinitePass.Score) : Prop :=
  ∃ m, Legal g s m ∧ HasScore g external judge s m q

/-- At every live state, the whole set of achievable outcomes is exactly the
union over its legal pass, ordinary placement and threat-consuming placement.
A terminal successor contributes its score; a live successor contributes all
of its achievable scores, including permanent waits. -/
theorem attainable_iff_first {g : Game B n} (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n) {s : State B n}
    (live : inspect g s = .live s) (q : InfinitePass.Score) :
    CanAttain g external judge s q ↔
      ∃ a : PlayableMoves.Action n, PlayableMoves.Allowed g s.core a ∧
        match step g a.move (.live s) with
        | .illegal => False
        | .stopped ending => payoff external judge ending.ending = q
        | .live child => CanAttain g external judge child q := by
  constructor
  · rintro ⟨m, legal, scored⟩
    have atOne : run g s m 1 = step g (m 0) (.live s) := by simp only [run, live]
    have allowed : m 0 ∈ g.legalMoves s.core :=
      (PlayableMoves.live_step_iff ..).1 (atOne ▸ legal 1)
    obtain ⟨a, ha, eq, _⟩ := (PlayableMoves.unique_legal_tag _ _ _).1 allowed
    refine ⟨a, ha, ?_⟩
    rw [eq, ← atOne]
    cases first : run g s m 1 with
    | illegal => exact (legal 1 first).elim
    | stopped endOf =>
      obtain ⟨z, ended, scoreEq⟩ := scored
      exact (congrArg (payoff external judge) (ends_deterministic (Ends.finite first) ended)).trans scoreEq
    | live child =>
      have permitted := legal_from_live first legal
      refine ⟨_, permitted, (hasScore_iff _ changes _ _ _ ⟨_, permitted⟩ _).2 ?_⟩
      exact ((hasScore_iff _ changes _ _ _ ⟨_, legal⟩ _).1 scored).trans
        (score_from_live changes external judge ⟨_, legal⟩ first)
  · rintro ⟨a, _, branch⟩
    let head : Nat → Move n := fun _ => a.move
    have atOne : run g s head 1 = step g a.move (.live s) := by simp only [run, live, head]
    rw [← atOne] at branch
    cases first : run g s head 1 with
    | illegal => simp [first] at branch
    | stopped endOf =>
      rw [first] at branch
      refine ⟨head, ?_, endOf.ending, Ends.finite first, branch⟩
      intro i
      cases i with
      | zero => simp [run, live]
      | succ i => simp [stopped_persists first (show 1 ≤ i+1 by omega)]
    | live child =>
      rw [first] at branch
      obtain ⟨m, _, legal, scored⟩ := attainable_from_live changes external judge first ⟨q, branch⟩
      exact ⟨m, legal, scored⟩

end Golver.GameModel.PlayContinuation
