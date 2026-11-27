import Std

/-! Infer an eventual period from a finite observation window. A guess can
be revised; an actually periodic tail eventually identifies both the earliest
onset and the shortest period. Observations may include full cores and moves. -/
namespace Golver.PeriodLearner

structure Span where
  stem : Nat
  extra : Nat
  deriving DecidableEq, Repr

def Span.period (s : Span) := s.extra + 1
def Span.size (s : Span) := s.stem + s.period

def Exact (x : Nat → α) (s : Span) : Prop :=
  ∀ i, s.stem ≤ i → x i = x (i + s.period)

def fits [DecidableEq α] (x : Nat → α) (cut : Nat) (s : Span) : Bool :=
  (List.range cut).all fun i =>
    if s.stem ≤ i ∧ i + s.period < cut then decide (x i = x (i + s.period)) else true

private theorem fits_iff [DecidableEq α] (x : Nat → α) (n : Nat) (s : Span) :
    fits x n s = true ↔ ∀ i, s.stem ≤ i → i + s.period < n → x i = x (i+s.period) := by
  simp only [fits, List.all_eq_true, List.mem_range]
  constructor
  · intro h i hi hj
    simpa [hi,hj] using h i (by omega)
  · intro h i _
    split <;> simp_all

/-- Enumerate candidates by increasing sum of onset and period. -/
def candidates : Nat → List Span
  | 0 => []
  | n+1 => candidates n ++ (List.range (n+1)).map (fun i => ⟨i,n-i⟩)

private theorem mem_candidates (s : Span) (n : Nat) : s ∈ candidates n ↔ s.size ≤ n := by
  induction n with
  | zero => simp [candidates,Span.size,Span.period]
  | succ n ih =>
    simp only [candidates,List.mem_append,ih,List.mem_map,List.mem_range]
    constructor
    · rintro (le | ⟨i,hi,eq⟩)
      · omega
      · cases eq; simp [Span.size,Span.period]; omega
    · intro le
      by_cases smaller : s.size ≤ n
      · exact Or.inl smaller
      · refine Or.inr ⟨s.stem, ?_, ?_⟩
        · simp [Span.size,Span.period] at *; omega
        · cases s with
          | mk a b =>
            congr 1
            simp [Span.size,Span.period] at *
            omega

private theorem prefix_candidates {a b : Nat} (le : a ≤ b) :
    ∃ tail, candidates b = candidates a ++ tail := by
  induction le with
  | refl => exact ⟨[],by simp⟩
  | step _ ih =>
    obtain ⟨tail,h⟩ := ih
    rename_i m _
    exact ⟨tail ++ (List.range (m+1)).map (fun i => ⟨i,m-i⟩),by simp [candidates,h,List.append_assoc]⟩

def guess [DecidableEq α] (x : Nat → α) (cut : Nat) : Option Span :=
  (candidates cut).find? (fits x cut)

theorem guess_only_prefix [DecidableEq α] (x y : Nat → α) (cut : Nat)
    (agree : ∀ i, i < cut → x i = y i) : guess x cut = guess y cut := by
  have eq (s : Span) : fits x cut s = fits y cut s := by
    apply Bool.eq_iff_iff.mpr
    rw [fits_iff, fits_iff]
    constructor <;> intro h i hi hj <;> have first := agree i (by omega) <;>
      have last := agree (i+s.period) hj <;> grind
  simp [guess,funext eq]

/-- A finite block readable directly from an observed prefix with at least
s.size symbols. The cycle starts at the returned stem length. -/
def blocks (x : Nat → α) (s : Span) : List α × List α :=
  ((List.range s.stem).map x, (List.range s.period).map fun i => x (s.stem+i))

theorem guess_in_window [DecidableEq α] (x : Nat → α) (cut : Nat) (s : Span)
    (chosen : guess x cut = some s) : s.size ≤ cut :=
  (mem_candidates ..).mp (List.mem_of_find?_eq_some chosen)

theorem blocks_only_prefix (x y : Nat → α) (cut : Nat) (s : Span) (within : s.size ≤ cut)
    (agree : ∀ i, i < cut → x i = y i) : blocks x s = blocks y s := by
  have h := within
  unfold Span.size at h
  unfold blocks
  congr 1 <;> apply List.map_congr_left <;> intro i hi <;>
    have bound := List.mem_range.mp hi <;> apply agree <;> omega

/-- Any rule on a candidate finite stem and nonempty cycle is a prefix
observer. The caller specifies the output for an empty sample. -/
def observe [DecidableEq α] (x : Nat → α) (cut : Nat) (initial : β)
    (judge : List α → List α → β) : β :=
  match guess x cut with
  | none => initial
  | some s => judge (blocks x s).1 (blocks x s).2

theorem observe_only_prefix [DecidableEq α] (x y : Nat → α) (cut : Nat) (initial : β)
    (judge : List α → List α → β) (agree : ∀ i, i < cut → x i = y i) :
    observe x cut initial judge = observe y cut initial judge := by
  unfold observe
  rw [← guess_only_prefix x y cut agree]
  cases h : guess x cut with
  | none => rfl
  | some s => simp only; rw [blocks_only_prefix x y cut s (guess_in_window x cut s h) agree]

private theorem shift (x : Nat → α) (s : Span) (h : Exact x s) {i : Nat}
    (after : s.stem ≤ i) (k : Nat) : x i = x (i+k*s.period) := by
  induction k with
  | zero => simp
  | succ k ih =>
    rw [Nat.succ_mul,← Nat.add_assoc]
    exact ih.trans (h _ (by omega))

/-- If the stream already has a periodic tail at the earlier onset, any
period holding later works from that earlier onset as well. -/
private theorem combine (x : Nat → α) (a b : Span) (ha : Exact x a) (hb : Exact x b) :
    Exact x ⟨a.stem,b.extra⟩ := by
  intro i hi
  change x i = x (i + b.period)
  change a.stem ≤ i at hi
  let offset := b.stem * a.period
  have large : b.stem ≤ offset := by
    dsimp [offset,Span.period]
    rw [Nat.mul_succ]; omega
  calc x i = x (i+offset) := shift x a ha hi b.stem
       _ = x ((i+offset)+b.period) := hb _ (by omega)
       _ = x ((i+b.period)+offset) := by rw [Nat.add_right_comm]
       _ = x (i+b.period) := (shift x a ha (by omega) b.stem).symm

private theorem least {P : Nat → Prop} (w : ∃ i, P i) :
    ∃ i, P i ∧ ∀ j, P j → i ≤ j := by
  obtain ⟨i,hi⟩ := w
  induction i using Nat.strongRecOn with
  | ind i ih =>
    by_cases prior : ∃ j, j < i ∧ P j
    · obtain ⟨j,hj,hp⟩ := prior
      exact ih j hj hp
    · exact ⟨i,hi, fun j hp => by by_cases h : i ≤ j; exact h; exact False.elim (prior ⟨j,by omega,hp⟩)⟩

def Least (x : Nat → α) (s : Span) : Prop :=
  Exact x s ∧ ∀ t, Exact x t → s.stem ≤ t.stem ∧ s.period ≤ t.period

private theorem least_span (x : Nat → α) (periodic : ∃ s, Exact x s) : ∃ s, Least x s := by
  obtain ⟨s,hs⟩ := periodic
  obtain ⟨stem,⟨a,ha⟩,first⟩ := least (P := fun k => ∃ e, Exact x ⟨k,e⟩) ⟨s.stem,s.extra,hs⟩
  obtain ⟨extra,⟨b,hb⟩,shortest⟩ := least (P := fun e => ∃ k, Exact x ⟨k,e⟩) ⟨s.extra,s.stem,hs⟩
  refine ⟨⟨stem,extra⟩,combine x ⟨stem,a⟩ ⟨b,extra⟩ ha hb, fun t ht => ?_⟩
  exact ⟨first _ ⟨_,ht⟩, Nat.succ_le_succ (shortest _ ⟨_,ht⟩)⟩

private theorem refuted [DecidableEq α] {x : Nat → α} {s} (bad : ¬ Exact x s) :
    ∃ n, ∀ k, n ≤ k → fits x k s = false := by
  classical
  have witness : ∃ i, s.stem ≤ i ∧ x i ≠ x (i+s.period) := by
    apply Classical.byContradiction
    intro no
    apply bad
    intro i hi
    apply Classical.byContradiction
    exact fun ne => no ⟨i,hi,ne⟩
  obtain ⟨i,hi,ne⟩ := witness
  refine ⟨i+s.period+1,fun k large => ?_⟩
  cases h : fits x k s with
  | false => rfl
  | true => exact False.elim (ne ((fits_iff ..).mp h i hi (by omega)))

private theorem classify_finite [DecidableEq α] (x : Nat → α) (xs : List Span) :
    ∃ n, ∀ k, n ≤ k → ∀ s ∈ xs, (fits x k s = true ↔ Exact x s) := by
  induction xs with
  | nil => exact ⟨0,by simp⟩
  | cons a l ih =>
    obtain ⟨n,hn⟩ := ih
    by_cases good : Exact x a
    · refine ⟨n,fun k h s mem => ?_⟩
      rcases List.mem_cons.mp mem with rfl | later
      · exact ⟨fun _ => good, fun _ => (fits_iff ..).mpr (fun i hi _ => good i hi)⟩
      · exact hn k h _ later
    · obtain ⟨m,hm⟩ := refuted good
      refine ⟨max n m,fun k h s mem => ?_⟩
      rcases List.mem_cons.mp mem with rfl | later
      · rw [hm k (by omega)]; simp [good]
      · exact hn k (by omega) _ later

/-- Guesses eventually stabilize to the canonical earliest onset and shortest
period, with no bound on when a false hypothesis finally fails. -/
theorem stabilizes [DecidableEq α] (x : Nat → α) (periodic : ∃ s, Exact x s) :
    ∃ s, Least x s ∧ ∃ n, ∀ k, n ≤ k → guess x k = some s := by
  obtain ⟨s,hs,small⟩ := least_span x periodic
  obtain ⟨n,hn⟩ := classify_finite x (candidates s.size)
  refine ⟨s,⟨hs,small⟩,max n s.size, fun k hk => ?_⟩
  obtain ⟨tail,ht⟩ := prefix_candidates (a := s.size) (b := k) (by omega)
  have found : (candidates s.size).find? (fits x k) = some s := by
    cases h : (candidates s.size).find? (fits x k) with
    | none =>
      have mem := (mem_candidates s s.size).mpr (Nat.le_refl _)
      have no := List.find?_eq_none.mp h s mem
      have yes := (hn k (by omega) s mem).mpr hs
      simp [yes] at no
    | some t =>
      have mem := List.mem_of_find?_eq_some h
      have exactT := (hn k (by omega) t mem).mp (List.find?_some h)
      have le := (mem_candidates ..).mp mem
      obtain ⟨a,b⟩ := small t exactT
      have st : t = s := by
        cases t; cases s; simp [Span.size,Span.period] at *; congr 1 <;> omega
      rw [st]
  simp [guess,ht,List.find?_append,found]

theorem observe_stabilizes [DecidableEq α] (x : Nat → α) (periodic : ∃ s, Exact x s)
    (initial : β) (judge : List α → List α → β) :
    ∃ s, Least x s ∧ ∃ n, ∀ k, n ≤ k →
      observe x k initial judge = judge (blocks x s).1 (blocks x s).2 := by
  obtain ⟨s,good,n,stable⟩ := stabilizes x periodic
  exact ⟨s,good,n,fun k hk => by simp [observe,stable k hk]⟩

/-- No particular incorrect guess can recur at arbitrarily late times. -/
theorem frequent_exact [DecidableEq α] (x : Nat → α) (s : Span)
    (often : ∀ n, ∃ k, n ≤ k ∧ guess x k = some s) : Exact x s := by
  by_cases good : Exact x s
  · exact good
  · obtain ⟨n,hn⟩ := refuted good
    obtain ⟨k,late,h⟩ := often n
    have ok := List.find?_some (by simpa [guess] using h : (candidates k).find? (fits x k) = some s)
    simp [hn k late] at ok

end Golver.PeriodLearner
