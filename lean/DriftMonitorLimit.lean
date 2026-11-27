import Std

/-! A threshold observed by a finite monitor cannot recognize the sign of
the *whole eventual period's* net resource change on every periodic play.
This concerns an abstract hub with two loops of costs +1 and -1. -/
namespace Golver.DriftMonitorLimit

/-- A nonempty macro move or a block of moves sends every starting memory
to a new memory and records whether a specified threshold was hit inside.
The empty block records no hit. -/
abbrev Block (k : Nat) := Fin k → Fin k × Bool

def append (a b : Block k) : Block k := fun s =>
  let (t, ha) := a s
  let (u, hb) := b t
  (u, ha || hb)

def copies (a : Block k) : Nat → Block k
  | 0 => fun s => (s, false)
  | n+1 => append (copies a n) a

/-- The threshold occurs at arbitrarily late block indices. On a repetition
of a fixed nonempty finite block this is equivalent to arbitrarily late
individual hits: each block contains only a finite number of observations. -/
def hitsOften (period : Block k) (s : Fin k) : Prop :=
  ∀ i, ∃ j, i ≤ j ∧ (period ((copies period j s).1)).2 = true

private def rows (alphabet : List α) : Nat → List (List α)
  | 0 => [[]]
  | n+1 => alphabet.flatMap (fun a => (rows alphabet n).map (a :: ·))

private theorem mem_rows (alphabet : List α) (xs : List α) (h : ∀ a ∈ xs, a ∈ alphabet) :
    xs ∈ rows alphabet xs.length := by
  induction xs with
  | nil => simp [rows]
  | cons a xs ih =>
    apply List.mem_flatMap.mpr
    exact ⟨a, h a (by simp), List.mem_map.mpr ⟨xs, ih (fun t ht => h t (by simp [ht])), rfl⟩⟩

private def table (a : Block k) := (List.finRange k).map a

private theorem table_inj (a b : Block k) (h : table a = table b) : a = b := by
  funext s
  have same := congrArg (fun xs => xs[s.val]?) h
  simpa [table] using same

/-- Two even numbers of positive laps, differing by at least two, have the
same full transition and threshold-hit table from *all* starting memories. -/
private theorem pump (a : Block k) :
    ∃ i j, i < j ∧ copies a (2*i+2) = copies a (2*j+2) := by
  classical
  let alphabet := (List.finRange k).flatMap (fun s => [(s,false), (s,true)])
  let catalog := rows alphabet k
  let t := fun i => table (copies a (2*i+2))
  have cover (i) : t i ∈ catalog := by
    have h := mem_rows alphabet (t i) (fun ⟨s,b⟩ _ => by
      apply List.mem_flatMap.mpr
      exact ⟨s, by simp, by cases b <;> simp⟩)
    simpa [catalog,t,table] using h
  apply Classical.byContradiction
  intro no
  have inj {i j} (ne : i ≠ j) : t i ≠ t j := by
    intro same
    have eq := table_inj _ _ same
    by_cases lt : i < j
    · exact no ⟨i,j,lt,eq⟩
    · exact no ⟨j,i,by omega,eq.symm⟩
  let count := catalog.length+1
  have distinct : ((List.range count).map t).Nodup :=
    List.pairwise_map.mpr (List.nodup_range.imp inj)
  have size := distinct.length_le_of_subset (l₂ := catalog) (fun x hx => by
    obtain ⟨i,_,rfl⟩ := List.mem_map.mp hx
    exact cover i)
  simp [count] at size
  omega

/-- For any deterministic finite threshold monitor there are two *purely
periodic* plays. Their positive/negative lap counts satisfy p < m < q, so
their net drifts have opposite signs. They cross the threshold infinitely
often together or finitely often together, from every starting memory. -/
theorem opposite_periods_indistinguishable (plus minus : Block k) :
    ∃ p m q : Nat, 0 < p ∧ p < m ∧ m < q ∧
      ∀ s, hitsOften (append (copies plus p) (copies minus m)) s ↔
           hitsOften (append (copies plus q) (copies minus m)) s := by
  obtain ⟨i,j,lt,eq⟩ := pump plus
  refine ⟨2*i+2,2*i+3,2*j+2,by omega,by omega,by omega,fun s => ?_⟩
  rw [eq]

end Golver.DriftMonitorLimit
