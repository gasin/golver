import ResourceBudget

/-! Symbolic funding of one prescribed trace at every finite initial stock.
The four counts suffice for affordability and the final balance. The time
of first failure, the order of paid events and alternative board moves are
separate observations. -/
namespace Golver.GameModel.TraceFunding

open ResourceBudget PlayableMoves

abbrev Trace (n : Nat) := List (Side × Action n)

private def zero : Stock := ⟨0, 0, 0, 0⟩

def add (x y : Stock) : Stock :=
  ⟨x.defensePass + y.defensePass, x.attackPass + y.attackPass,
   x.defenseThreat + y.defenseThreat, x.attackThreat + y.attackThreat⟩

private def demand : Side × Action n → Stock
  | (.defense, .pass) => ⟨1, 0, 0, 0⟩
  | (.attack, .pass) => ⟨0, 1, 0, 0⟩
  | (.defense, .withThreat _) => ⟨0, 0, 1, 0⟩
  | (.attack, .withThreat _) => ⟨0, 0, 0, 1⟩
  | (_, .ordinary _) => zero

/-- Count all pass attempts, including those that would be dry at some stocks. -/
def summarize : Trace n → Stock
  | [] => zero
  | m :: ms => add (demand m) (summarize ms)

def run (b : Stock) : Trace n → Option Stock
  | [] => some b
  | (side, action) :: ms => (b.charge side action).bind fun next => run next ms

private def subtract (b d : Stock) : Stock :=
  ⟨b.defensePass - d.defensePass, b.attackPass - d.attackPass,
   b.defenseThreat - d.defenseThreat, b.attackThreat - d.attackThreat⟩

/-- An unpaid ko threat blocks the trace. Passes always proceed, with
natural subtraction ensuring that a depleted pass stock stays at zero. -/
def settle (b d : Stock) : Option Stock :=
  if d.defenseThreat ≤ b.defenseThreat ∧ d.attackThreat ≤ b.attackThreat then
    some (subtract b d)
  else none

private theorem settle_yes (b d : Stock)
    (pay : d.defenseThreat ≤ b.defenseThreat ∧ d.attackThreat ≤ b.attackThreat) :
    settle b d = some (subtract b d) := ite_eq_left pay

private theorem settle_no (b d : Stock)
    (denied : ¬ (d.defenseThreat ≤ b.defenseThreat ∧ d.attackThreat ≤ b.attackThreat)) :
    settle b d = none := ite_eq_right denied

theorem summarize_append (u v : Trace n) :
    summarize (u ++ v) = add (summarize u) (summarize v) := by
  induction u with
  | nil => simp [summarize, add, zero]
  | cons m ms ih => simp [summarize, ih, add, Nat.add_assoc]

private theorem charge_is_settle (b : Stock) (s : Side) (a : Action n) :
    b.charge s a = settle b (demand (s,a)) := by
  cases a <;> cases s <;> simp [Stock.charge, settle, demand, subtract, zero]
  all_goals split <;> split <;> simp_all <;> omega

theorem settle_add (b x y : Stock) :
    (settle b x).bind (fun r => settle r y) = settle b (add x y) := by
  by_cases first : x.defenseThreat ≤ b.defenseThreat ∧ x.attackThreat ≤ b.attackThreat
  · have equivalent :
        (y.defenseThreat ≤ (subtract b x).defenseThreat ∧
         y.attackThreat ≤ (subtract b x).attackThreat) ↔
        ((add x y).defenseThreat ≤ b.defenseThreat ∧ (add x y).attackThreat ≤ b.attackThreat) := by
      simp only [subtract, add]
      omega
    by_cases remaining : y.defenseThreat ≤ (subtract b x).defenseThreat ∧
        y.attackThreat ≤ (subtract b x).attackThreat
    · rw [settle_yes b x first, Option.bind_some, settle_yes _ y remaining,
          settle_yes b _ (equivalent.mp remaining)]
      simp [subtract, add, Nat.sub_sub]
    · rw [settle_yes b x first, Option.bind_some, settle_no _ y remaining,
          settle_no b _ (fun both => remaining (equivalent.mpr both))]
  · have impossible : ¬ (x.defenseThreat + y.defenseThreat ≤ b.defenseThreat ∧
        x.attackThreat + y.attackThreat ≤ b.attackThreat) := by omega
    simp [settle, first, add, impossible]

/-- Sequentially charging each move is equivalent to one test on the
summary. No bound is assumed on any coordinate of the initial stock. -/
theorem run_eq_settle (b : Stock) (w : Trace n) :
    run b w = settle b (summarize w) := by
  induction w generalizing b with
  | nil => simp [run, summarize, settle, zero, subtract]
  | cons a ms ih =>
    rcases a with ⟨s,a⟩
    simp only [run, summarize, charge_is_settle, ih, settle_add]

theorem funded_iff (b : Stock) (w : Trace n) :
    (run b w).isSome = true ↔
      (summarize w).defenseThreat ≤ b.defenseThreat ∧
      (summarize w).attackThreat ≤ b.attackThreat := by
  rw [run_eq_settle]
  unfold settle
  split <;> simp_all

theorem rejected_iff (b : Stock) (w : Trace n) :
    run b w = none ↔ b.defenseThreat < (summarize w).defenseThreat ∨
      b.attackThreat < (summarize w).attackThreat := by
  rw [run_eq_settle]
  unfold settle
  split <;> simp_all <;> omega

/-- Every stock funding trace `u` also funds `v` exactly when `v`
requires no more ko threats from either side. Testing the stock with
precisely the demands of `u` witnesses necessity. -/
theorem funding_inclusion_iff (u v : Trace n) :
    (∀ b, (run b u).isSome = true → (run b v).isSome = true) ↔
      (summarize v).defenseThreat ≤ (summarize u).defenseThreat ∧
      (summarize v).attackThreat ≤ (summarize u).attackThreat := by
  constructor
  · intro incl
    have pays := incl (summarize u) ((funded_iff ..).2 ⟨Nat.le_refl _, Nat.le_refl _⟩)
    exact (funded_iff ..).1 pays
  · intro bounds b funded
    obtain ⟨d,a⟩ := (funded_iff ..).1 funded
    exact (funded_iff ..).2 ⟨Nat.le_trans bounds.1 d, Nat.le_trans bounds.2 a⟩

def repeats (w : Trace n) : Nat → Trace n
  | 0 => []
  | k+1 => w ++ repeats w k

def scale (k : Nat) (d : Stock) : Stock :=
  ⟨k*d.defensePass, k*d.attackPass, k*d.defenseThreat, k*d.attackThreat⟩

theorem summarize_repeats (w : Trace n) (k : Nat) :
    summarize (repeats w k) = scale k (summarize w) := by
  induction k with
  | zero => simp [repeats, summarize, scale, zero]
  | succ k ih => simp [repeats, summarize_append, ih, scale, add, Nat.succ_mul, Nat.add_comm]

/-- One finite calculation for the whole family of repeated traces. -/
theorem repeats_funded_iff (b : Stock) (w : Trace n) (k : Nat) :
    (run b (repeats w k)).isSome = true ↔
      k * (summarize w).defenseThreat ≤ b.defenseThreat ∧
      k * (summarize w).attackThreat ≤ b.attackThreat := by
  simp only [funded_iff, summarize_repeats, scale]

theorem each_repeat_fundable (w : Trace n) (k : Nat) :
    ∃ b : Stock, (run b (repeats w k)).isSome = true :=
  ⟨scale k (summarize w), (repeats_funded_iff ..).2 ⟨Nat.le_refl _, Nat.le_refl _⟩⟩

/-- One finite stock covers every repetition exactly when neither side
is ever required to use a ko threat in the block. -/
theorem all_repeats_funded_iff (b : Stock) (w : Trace n) :
    (∀ k, (run b (repeats w k)).isSome = true) ↔
      (summarize w).defenseThreat = 0 ∧ (summarize w).attackThreat = 0 := by
  constructor
  · intro allFunded
    have zeroDemand (d stock : Nat) (bounded : ∀ k, k * d ≤ stock) : d = 0 := by
      by_cases h : d = 0
      · exact h
      · have ge := Nat.mul_le_mul_left (stock + 1) (show 1 ≤ d by omega)
        have cap := bounded (stock + 1)
        simp only [Nat.mul_one] at ge
        omega
    exact ⟨zeroDemand _ _ fun k => ((repeats_funded_iff ..).1 (allFunded k)).1,
      zeroDemand _ _ fun k => ((repeats_funded_iff ..).1 (allFunded k)).2⟩
  · rintro ⟨d,a⟩ k
    simp [repeats_funded_iff, d, a]

end Golver.GameModel.TraceFunding
