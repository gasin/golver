import ResourceBudget

/-! Compare two valuations across every finite starting stock. The last
example concerns the first unaffordable demand in a prescribed threat
schedule. A player may choose another continuation in a board game. -/
namespace Golver.GameModel.BudgetProfile

open ResourceBudget

abbrev Profile (grades : Nat) := Stock → Fin grades

/-- At each initial endowment the right-hand profile offers the defender
at least the grade of the left-hand profile. -/
def DominatedBy (left right : Profile grades) : Prop :=
  ∀ stock, left stock ≤ right stock

theorem DominatedBy.refl (p : Profile grades) : DominatedBy p p :=
  fun _ => Fin.le_refl _

theorem DominatedBy.trans {p q r : Profile grades}
    (pq : DominatedBy p q) (qr : DominatedBy q r) : DominatedBy p r :=
  fun stock => Fin.le_trans (pq stock) (qr stock)

theorem DominatedBy.antisymm {p q : Profile grades}
    (pq : DominatedBy p q) (qp : DominatedBy q p) : p = q := by
  funext stock
  exact Fin.le_antisymm (pq stock) (qp stock)

/-- Every endowment has a representative in the list that preserves
both grades simultaneously. Distinct profiles may need different lists. -/
def RepresentedTogether (reps : List Stock) (p q : Profile grades) : Prop :=
  ∀ b, ∃ r ∈ reps, p r = p b ∧ q r = q b

private theorem all_representatives_iff {reps : List Stock} {p q : Profile grades}
    (covers : RepresentedTogether reps p q) (test : Fin grades → Fin grades → Bool) :
    (reps.all fun r => test (p r) (q r)) = true ↔ ∀ b, test (p b) (q b) = true := by
  rw [List.all_eq_true]
  constructor
  · intro passes b
    obtain ⟨r, mem, eqP, eqQ⟩ := covers b
    exact eqQ ▸ eqP ▸ passes r mem
  · exact fun allStocks r _ => allStocks r

theorem finite_dominance_iff {reps : List Stock} {p q : Profile grades}
    (covers : RepresentedTogether reps p q) :
    (reps.all fun r => decide (p r ≤ q r)) = true ↔ DominatedBy p q := by
  simpa [DominatedBy] using all_representatives_iff covers (fun x y => decide (x ≤ y))

theorem finite_equality_iff {reps : List Stock} {p q : Profile grades}
    (covers : RepresentedTogether reps p q) :
    (reps.all fun r => decide (p r = q r)) = true ↔ p = q := by
  rw [all_representatives_iff covers (fun x y => decide (x = y))]
  simp only [decide_eq_true_eq]
  exact ⟨funext, fun eq b => congrFun eq b⟩

private theorem pass_le_sum {b : Stock} {probes : List Stock} (mem : b ∈ probes) :
    b.defensePass ≤ (probes.map Stock.defensePass).sum := by
  induction probes with
  | nil => simp at mem
  | cons x xs ih =>
    simp only [List.map_cons, List.sum_cons]
    obtain rfl | later := List.mem_cons.mp mem
    · omega
    · have := ih later; omega

/-- A fixed finite list of tests, without the coverage hypothesis, can
miss a genuine difference even between two computable binary profiles. -/
theorem fixed_samples_can_miss (probes : List Stock) :
    ∃ p q : Profile 2, (probes.all fun s => decide (p s = q s)) = true ∧ p ≠ q := by
  let hidden : Stock := ⟨(probes.map Stock.defensePass).sum + 1, 0, 0, 0⟩
  have absent : hidden ∉ probes := by
    intro mem
    have bound := pass_le_sum mem
    dsimp [hidden] at bound
    omega
  let p : Profile 2 := fun _ => 0
  let q : Profile 2 := fun s => if s = hidden then 1 else 0
  refine ⟨p, q, List.all_eq_true.mpr ?_, ?_⟩
  · intro s mem
    have distinct : s ≠ hidden := fun eq => absent (eq ▸ mem)
    simp [p, q, distinct]
  · intro eq
    have clash := congrFun eq hidden
    simp [p, q] at clash

/-- Demand `extra+1` threats from defense, then that many from attack,
and repeat. Stop at the first demand its owner cannot pay. Only threat
events occur in this projection, so consecutive demands from one side
need not be consecutive moves on the board. -/
def attackFailsFirst (extra defense attack : Nat) : Bool :=
  let width := extra + 1
  if defense < width then false
  else if attack < width then true
  else attackFailsFirst extra (defense - width) (attack - width)
termination_by attack
decreasing_by omega

/-- Each pair already funded by the attacker requires one complete
defender pair; the defender pays a further pair before the failure. -/
theorem two_threat_threshold (defense attack : Nat) :
    attackFailsFirst 1 defense attack = true ↔ 2 * (attack / 2 + 1) ≤ defense := by
  induction attack using Nat.strongRecOn generalizing defense with
  | ind a ih =>
    rw [attackFailsFirst]
    split
    · simp only [Bool.false_eq_true, false_iff]
      omega
    · split
      · simp only [true_iff]
        omega
      · rw [ih (a - 2) (by omega)]
        omega

/-- With any finite number of complete pairs already covered, a lead
of one threat fails at the even stock and succeeds at the next odd stock. -/
theorem one_extra_alternates (pairs : Nat) :
    attackFailsFirst 1 (2*pairs+1) (2*pairs) = false ∧
    attackFailsFirst 1 (2*pairs+2) (2*pairs+1) = true := by
  constructor
  · cases h : attackFailsFirst 1 (2*pairs+1) (2*pairs) with
    | false => rfl
    | true => have := (two_threat_threshold _ _).1 h; omega
  · apply (two_threat_threshold _ _).2
    omega

/-- Grade 1 means attack is the first side unable to pay in this schedule. -/
def demandProfile (extra : Nat) : Profile 2 := fun stock =>
  if attackFailsFirst extra stock.defenseThreat stock.attackThreat then 1 else 0

/-- At (defense, attack) = (2,1) pairs outlast triples. At (3,2) the
comparison reverses, despite the same one-threat lead in both endowments. -/
theorem pairs_triples_incomparable :
    ¬ DominatedBy (demandProfile 1) (demandProfile 2) ∧
    ¬ DominatedBy (demandProfile 2) (demandProfile 1) := by
  constructor
  · intro h
    have bound := h ⟨0,0,2,1⟩
    exact (by decide +kernel : ¬ demandProfile 1 ⟨0,0,2,1⟩ ≤ demandProfile 2 ⟨0,0,2,1⟩) bound
  · intro h
    have bound := h ⟨0,0,3,2⟩
    exact (by decide +kernel : ¬ demandProfile 2 ⟨0,0,3,2⟩ ≤ demandProfile 1 ⟨0,0,3,2⟩) bound

/-- A convention for deciding which finite endowment matters first when
profiles cross. Numbering all stocks injectively allows gaps in the numbers. -/
structure Priority where
  key : Stock → Nat
  injective : ∀ {s t}, key s = key t → s = t

namespace Priority

/-- A witness that four unbounded coordinates admit a priority. The
numbering here is an example, with no preferred game interpretation. -/
private def pairCode (a : Nat) : Nat → Nat
  | 0 => 2*a
  | b+1 => 2 * pairCode a b + 1

private theorem pairCode_inj {a b c d : Nat} (h : pairCode a b = pairCode c d) :
    a = c ∧ b = d := by
  induction b generalizing d with
  | zero =>
    cases d <;> simp only [pairCode] at h <;> omega
  | succ b ih =>
    cases d with
    | zero => simp only [pairCode] at h; omega
    | succ d =>
      simp only [pairCode] at h
      obtain ⟨rfl, rfl⟩ := ih (d := d) (by omega)
      exact ⟨rfl, rfl⟩

def exampleNumbering : Priority where
  key b := pairCode b.defensePass (pairCode b.attackPass (pairCode b.defenseThreat b.attackThreat))
  injective := by
    intro s t eq
    obtain ⟨dp, tail⟩ := pairCode_inj eq
    obtain ⟨ap, tail⟩ := pairCode_inj tail
    obtain ⟨dk, ak⟩ := pairCode_inj tail
    cases s; cases t; simp_all

private theorem least_difference (priority : Priority) {p q : Profile grades} (ne : p ≠ q) :
    ∃ s, p s ≠ q s ∧ ∀ t, priority.key t < priority.key s → p t = q t := by
  classical
  obtain ⟨s, diff⟩ : ∃ s, p s ≠ q s := by
    exact Classical.not_forall.mp (fun everywhere => ne (funext everywhere))
  generalize level : priority.key s = k
  induction k using Nat.strongRecOn generalizing s with
  | ind k ih =>
    by_cases earlier : ∃ t, priority.key t < k ∧ p t ≠ q t
    · obtain ⟨t,lt,neq⟩ := earlier
      exact ih _ lt t neq rfl
    · exact ⟨s, diff, fun t lt => Classical.byContradiction fun neq =>
        earlier ⟨t, level ▸ lt, neq⟩⟩

def FirstLT (priority : Priority) (p q : Profile grades) : Prop :=
  ∃ s, p s < q s ∧ ∀ t, priority.key t < priority.key s → p t = q t

/-- The first stock whose grades differ decides. Equality means agreement
for every finite stock. -/
def FirstLE (priority : Priority) (p q : Profile grades) : Prop :=
  p = q ∨ priority.FirstLT p q

private theorem FirstLT.trans {priority : Priority} {p q r : Profile grades}
    (pq : priority.FirstLT p q) (qr : priority.FirstLT q r) : priority.FirstLT p r := by
  obtain ⟨s, atS, beforeS⟩ := pq
  obtain ⟨t, atT, beforeT⟩ := qr
  rcases Nat.lt_trichotomy (priority.key s) (priority.key t) with lt | eq | gt
  · exact ⟨s, beforeT s lt ▸ atS, fun u hu => (beforeS u hu).trans (beforeT u (Nat.lt_trans hu lt))⟩
  · have same := priority.injective eq
    subst t
    exact ⟨s, Fin.lt_trans atS atT, fun u hu => (beforeS u hu).trans (beforeT u hu)⟩
  · exact ⟨t, (beforeS t gt).symm ▸ atT, fun u hu => (beforeS u (Nat.lt_trans hu gt)).trans (beforeT u hu)⟩

theorem FirstLE.refl (priority : Priority) (p : Profile grades) : priority.FirstLE p p :=
  Or.inl rfl

theorem FirstLE.trans {priority : Priority} {p q r : Profile grades}
    (pq : priority.FirstLE p q) (qr : priority.FirstLE q r) : priority.FirstLE p r := by
  obtain rfl | strictPQ := pq
  · exact qr
  obtain rfl | strictQR := qr
  · exact Or.inr strictPQ
  exact Or.inr (strictPQ.trans strictQR)

theorem FirstLE.antisymm {priority : Priority} {p q : Profile grades}
    (pq : priority.FirstLE p q) (qp : priority.FirstLE q p) : p = q := by
  obtain eq | strictPQ := pq
  · exact eq
  obtain eq | strictQP := qp
  · exact eq.symm
  obtain ⟨s, bad, _⟩ := strictPQ.trans strictQP
  exact (Nat.lt_irrefl (p s).val bad).elim

theorem FirstLE.total (priority : Priority) (p q : Profile grades) :
    priority.FirstLE p q ∨ priority.FirstLE q p := by
  by_cases eq : p = q
  · exact Or.inl (Or.inl eq)
  obtain ⟨s, ne, earlier⟩ := least_difference priority eq
  by_cases lt : p s < q s
  · exact Or.inl (Or.inr ⟨s, lt, earlier⟩)
  · exact Or.inr (Or.inr ⟨s, by omega, fun t ht => (earlier t ht).symm⟩)

theorem firstLE_of_dominatedBy (priority : Priority) {p q : Profile grades}
    (dominates : DominatedBy p q) : priority.FirstLE p q := by
  by_cases eq : p = q
  · exact Or.inl eq
  obtain ⟨s, ne, earlier⟩ := least_difference priority eq
  have bound := dominates s
  exact Or.inr ⟨s, by omega, earlier⟩

/-- Place one chosen endowment first, preserving the priorities of all others. -/
def putFirst (priority : Priority) (first : Stock) : Priority where
  key s := if s = first then 0 else priority.key s + 1
  injective := by
    intro s t h
    by_cases sFirst : s = first <;> by_cases tFirst : t = first <;> simp_all
    exact priority.injective h

theorem firstLT_at (priority : Priority) {p q : Profile grades}
    {s : Stock} (lt : p s < q s) : (priority.putFirst s).FirstLT p q := by
  exact ⟨s, lt, fun _ earlier => by simp [putFirst] at earlier⟩

/-- Opposite first endowments reverse the total comparison of the same
two schedules while preserving all pointwise dominances. -/
theorem alternative_orderings :
    ∃ u v : Priority, u.FirstLT (demandProfile 1) (demandProfile 2) ∧
      v.FirstLT (demandProfile 2) (demandProfile 1) := by
  let pairsLose : Stock := ⟨0, 0, 3, 2⟩
  let triplesLose : Stock := ⟨0, 0, 2, 1⟩
  exact ⟨exampleNumbering.putFirst pairsLose, exampleNumbering.putFirst triplesLose,
    firstLT_at _ (s := pairsLose) (by decide +kernel),
    firstLT_at _ (s := triplesLose) (by decide +kernel)⟩

end Priority
end Golver.GameModel.BudgetProfile
