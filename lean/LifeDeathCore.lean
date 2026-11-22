import Init.Data.List.OfFn
import Init.Data.List.Pairwise
import Init.Data.List.Perm

namespace Golver

inductive Result where
  | alive
  | dead
  | other

/-- The result of playing both strategies from a starting state. `none` is undefined. -/
abbrev Outcome (State AttackStrategy DefenseStrategy : Type) :=
  State → AttackStrategy → DefenseStrategy → Option Result

def Alive {State AttackStrategy DefenseStrategy : Type}
    (outcome : Outcome State AttackStrategy DefenseStrategy) (s : State) : Prop :=
  ∃ defense, ∀ attack, outcome s attack defense = some Result.alive

def Dead {State AttackStrategy DefenseStrategy : Type}
    (outcome : Outcome State AttackStrategy DefenseStrategy) (s : State) : Prop :=
  ∃ attack, ∀ defense, outcome s attack defense = some Result.dead

theorem alive_dead_exclusive {State AttackStrategy DefenseStrategy : Type}
    (outcome : Outcome State AttackStrategy DefenseStrategy) (s : State) :
    ¬ (Alive outcome s ∧ Dead outcome s) := by
  intro both
  rcases both with ⟨⟨defense, guaranteesAlive⟩, ⟨attack, guaranteesDead⟩⟩
  have sameResult : Result.alive = Result.dead :=
    Option.some.inj ((guaranteesAlive attack).symm.trans (guaranteesDead defense))
  cases sameResult

def StopsAt {State : Type} (isEnd : State → Prop) (play : Nat → State) (i : Nat) : Prop :=
  isEnd (play i) ∨ ∃ j, j < i ∧ play j = play i

def FirstStopAt {State : Type} (isEnd : State → Prop) (play : Nat → State) (i : Nat) : Prop :=
  StopsAt isEnd play i ∧ ∀ j, j < i → ¬ StopsAt isEnd play j

theorem first_stop_exists_at_or_before {State : Type}
    (isEnd : State → Prop) (play : Nat → State) {i : Nat}
    (stop : StopsAt isEnd play i) :
    ∃ j, j ≤ i ∧ FirstStopAt isEnd play j := by
  classical
  induction i using Nat.strongRecOn with
  | ind i earlier =>
    by_cases hasEarlierStop : ∃ j, j < i ∧ StopsAt isEnd play j
    · rcases hasEarlierStop with ⟨j, before, stopAtJ⟩
      rcases earlier j before stopAtJ with ⟨k, atMostJ, firstAtK⟩
      exact ⟨k, Nat.le_trans atMostJ (Nat.le_of_lt before), firstAtK⟩
    · refine ⟨i, Nat.le_refl i, stop, ?_⟩
      intro j before stopAtJ
      exact hasEarlierStop ⟨j, before, stopAtJ⟩

theorem first_stop_unique {State : Type}
    (isEnd : State → Prop) (play : Nat → State) {i j : Nat}
    (firstAtI : FirstStopAt isEnd play i) (firstAtJ : FirstStopAt isEnd play j) :
    i = j := by
  rcases Nat.lt_trichotomy i j with before | equal | after
  · exact (firstAtJ.2 i before firstAtI.1).elim
  · exact equal
  · exact (firstAtI.2 j after firstAtJ.1).elim

theorem terminal_and_revisit_disjoint_at_first_stop {State : Type}
    (isEnd : State → Prop) (play : Nat → State) {i : Nat}
    (first : FirstStopAt isEnd play i) :
    ¬ (isEnd (play i) ∧ ∃ j, j < i ∧ play j = play i) := by
  intro both
  rcases both with ⟨atEnd, j, before, sameState⟩
  have earlierEnd : isEnd (play j) := by
    rw [sameState]
    exact atEnd
  exact first.2 j before (Or.inl earlierEnd)

/-- The first N+1 observations are covered by a list of N reachable states. -/
theorem stops_by_reachable_count {State : Type}
    (isEnd : State → Prop) (play : Nat → State) (reachable : List State)
    (covered : ∀ i, i ≤ reachable.length → play i ∈ reachable) :
    ∃ i, i ≤ reachable.length ∧ StopsAt isEnd play i := by
  apply Classical.byContradiction
  intro noStop
  let visited := List.ofFn (n := reachable.length + 1) (fun i => play i.val)
  have distinct : visited.Nodup := by
    apply List.nodup_iff_eq_of_getElem_eq.mpr
    intro i j hi hj sameState
    have hiBound : i ≤ reachable.length := by
      apply Nat.le_of_lt_succ
      simpa only [visited, List.length_ofFn] using hi
    have hjBound : j ≤ reachable.length := by
      apply Nat.le_of_lt_succ
      simpa only [visited, List.length_ofFn] using hj
    have sameObservation : play i = play j := by
      simpa only [visited, List.getElem_ofFn] using sameState
    rcases Nat.lt_trichotomy i j with earlier | equal | later
    · exact (noStop ⟨j, hjBound, Or.inr ⟨i, earlier, sameObservation⟩⟩).elim
    · exact equal
    · exact (noStop ⟨i, hiBound, Or.inr ⟨j, later, sameObservation.symm⟩⟩).elim
  have contained : visited ⊆ reachable := by
    intro state seen
    rcases List.mem_ofFn.mp seen with ⟨i, rfl⟩
    exact covered i.val (Nat.le_of_lt_succ i.isLt)
  have bound := distinct.length_le_of_subset contained
  have impossible : reachable.length + 1 ≤ reachable.length := by
    simpa only [visited, List.length_ofFn] using bound
  exact Nat.not_succ_le_self _ impossible

end Golver
