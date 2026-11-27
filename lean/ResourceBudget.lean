import PlayableMoves

/-! External stocks for a single finite initial endowment. Budget legality is
intersected with physical legality. A dry pass remains physically available
and earns no external pass resource. A ko recapture requires an available
threat. Ordinary placements do not spend external resources. -/
namespace Golver.GameModel.ResourceBudget

open PlayableMoves

structure Stock where
  defensePass : Nat
  attackPass : Nat
  defenseThreat : Nat
  attackThreat : Nat
  deriving DecidableEq, Repr

namespace Stock

def total (b : Stock) : Nat :=
  b.defensePass + b.attackPass + b.defenseThreat + b.attackThreat

def Within (b initial : Stock) : Prop :=
  b.defensePass ≤ initial.defensePass ∧ b.attackPass ≤ initial.attackPass ∧
  b.defenseThreat ≤ initial.defenseThreat ∧ b.attackThreat ≤ initial.attackThreat

theorem Within.refl (b : Stock) : b.Within b :=
  ⟨Nat.le_refl _, Nat.le_refl _, Nat.le_refl _, Nat.le_refl _⟩

theorem Within.trans {a b c : Stock} (ab : a.Within b) (bc : b.Within c) : a.Within c :=
  ⟨Nat.le_trans ab.1 bc.1, Nat.le_trans ab.2.1 bc.2.1,
    Nat.le_trans ab.2.2.1 bc.2.2.1, Nat.le_trans ab.2.2.2 bc.2.2.2⟩

def states (initial : Stock) : List Stock :=
  (List.range (initial.defensePass + 1)).flatMap fun dp =>
  (List.range (initial.attackPass + 1)).flatMap fun ap =>
  (List.range (initial.defenseThreat + 1)).flatMap fun dk =>
  (List.range (initial.attackThreat + 1)).map fun ak => ⟨dp, ap, dk, ak⟩

@[simp] theorem mem_states (b initial : Stock) : b ∈ initial.states ↔ b.Within initial := by
  cases b
  simp only [states, Within, List.mem_flatMap, List.mem_map, List.mem_range, Stock.mk.injEq,
    Nat.lt_succ_iff]
  constructor
  · rintro ⟨_, hdp, _, hap, _, hdk, _, hak, rfl, rfl, rfl, rfl⟩
    exact ⟨hdp, hap, hdk, hak⟩
  · rintro ⟨hdp, hap, hdk, hak⟩
    exact ⟨_, hdp, _, hap, _, hdk, _, hak, rfl, rfl, rfl, rfl⟩

def charge (b : Stock) (turn : Side) (action : Action n) : Option Stock :=
  match action, turn with
  | .ordinary _, _ => some b
  | .pass, .defense => some { b with defensePass := b.defensePass - 1 }
  | .pass, .attack => some { b with attackPass := b.attackPass - 1 }
  | .withThreat _, .defense =>
    if b.defenseThreat = 0 then none else some { b with defenseThreat := b.defenseThreat - 1 }
  | .withThreat _, .attack =>
    if b.attackThreat = 0 then none else some { b with attackThreat := b.attackThreat - 1 }

theorem pass_available (b : Stock) (turn : Side) : ∃ r, b.charge turn (.pass : Action n) = some r := by
  cases turn <;> exact ⟨_, rfl⟩

theorem charge_within {b r : Stock} {turn : Side} {a : Action n}
    (h : b.charge turn a = some r) : r.Within b := by
  cases a <;> cases turn <;> simp only [charge] at h
  all_goals (try split at h) <;> cases h <;> simp [Within]

/-- In a funded step the only zero-cost moves are ordinary placements and a
pass by a side with no remaining pass stock. -/
def Free (b : Stock) (turn : Side) (action : Action n) : Prop :=
  match action, turn with
  | .ordinary _, _ => True
  | .pass, .defense => b.defensePass = 0
  | .pass, .attack => b.attackPass = 0
  | .withThreat _, _ => False

theorem charge_accounting {b r : Stock} {turn : Side} {a : Action n}
    (h : b.charge turn a = some r) :
    (b.Free turn a ∧ r = b) ∨ (¬ b.Free turn a ∧ r.total + 1 = b.total) := by
  cases b with
  | mk dp ap dk ak =>
    cases a <;> cases turn <;> simp only [charge] at h
    all_goals (try split at h) <;> cases h <;> simp_all [Free, total] <;> omega

/-- A funded infinite stream describes the resource component of a play.
Additional board legality and strategy restrictions can only remove streams. -/
def Funded (turn : Nat → Side) (action : Nat → Action n) (balance : Nat → Stock) : Prop :=
  ∀ t, (balance t).charge (turn t) (action t) = some (balance (t+1))

theorem Funded.within_initial {turn : Nat → Side} {action : Nat → Action n}
    {balance : Nat → Stock} (h : Funded turn action balance) (t : Nat) :
    (balance t).Within (balance 0) := by
  induction t with
  | zero => exact Within.refl _
  | succ t ih => exact (charge_within (h t)).trans ih

/-- Number of external resource units spent in the first `t` moves. A dry
pass is omitted, independently of how many board moves separate paid actions. -/
def paidCount (balance : Nat → Stock) : Nat → Nat
  | 0 => 0
  | t+1 => paidCount balance t + (if balance (t+1) = balance t then 0 else 1)

theorem Funded.paidCount_add_remaining {turn : Nat → Side} {action : Nat → Action n}
    {balance : Nat → Stock} (h : Funded turn action balance) (t : Nat) :
    paidCount balance t + (balance t).total = (balance 0).total := by
  induction t with
  | zero => simp [paidCount]
  | succ t ih =>
    rcases charge_accounting (h t) with ⟨_, eq⟩ | ⟨_, cost⟩
    · simpa [paidCount, eq] using ih
    · have ne : balance (t+1) ≠ balance t := by
        intro eq
        rw [eq] at cost
        omega
      simp [paidCount, ne]
      omega

private theorem total_antitone {turn : Nat → Side} {action : Nat → Action n}
    {balance : Nat → Stock} (h : Funded turn action balance) {i j : Nat} (ij : i ≤ j) :
    (balance j).total ≤ (balance i).total := by
  obtain ⟨k, rfl⟩ := Nat.exists_eq_add_of_le ij
  clear ij
  induction k with
  | zero => exact Nat.le_refl _
  | succ k ih =>
    change (balance ((i+k)+1)).total ≤ (balance i).total
    rcases charge_accounting (h (i+k)) with ⟨_, eq⟩ | ⟨_, cost⟩
    · rw [eq]
      exact ih
    · omega

/-- Arbitrary (even aperiodic) infinite plays from a finite stock have a suffix
of zero-cost moves. No common move index or initial stock bound is required. -/
theorem Funded.eventually_free {turn : Nat → Side} {action : Nat → Action n}
    {balance : Nat → Stock} (h : Funded turn action balance) :
    ∃ cut, ∀ t ≥ cut, (balance t).Free (turn t) (action t) := by
  suffices stable : ∀ d i, (balance i).total = d →
      ∃ cut, ∀ t ≥ cut, (balance t).Free (turn t) (action t) by
    exact stable _ 0 rfl
  intro d
  induction d using Nat.strongRecOn with
  | ind d ih =>
    intro i hi
    by_cases allFree : ∀ t ≥ i, (balance t).Free (turn t) (action t)
    · exact ⟨i, allFree⟩
    · have paid : ∃ t, i ≤ t ∧ ¬ (balance t).Free (turn t) (action t) := by
        exact Classical.byContradiction fun none => allFree fun t it =>
          Classical.byContradiction fun nfree => none ⟨t, it, nfree⟩
      obtain ⟨t, it, nfree⟩ := paid
      rcases charge_accounting (h t) with ⟨free, _⟩ | ⟨_, cost⟩
      · exact False.elim (nfree free)
      · have le := total_antitone h it
        exact ih _ (by omega) (t+1) rfl

end Stock
end Golver.GameModel.ResourceBudget
