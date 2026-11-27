import CycleDominance

/-! One player controls how long to delay the same exit. The opponent can
observe the chosen number of laps and can reply differently after each delay.
Any opportunity to interrupt a lap must be accounted for separately. -/
namespace Golver.GameModel.VoluntaryCycle

open CycleDominance
open InfinitePass (Score)
variable {Own Reply : Type} [Nonempty Reply]

/-- None means actually continuing forever. A finite exit also selects the
player's continuation policy. No bound is put on the number of laps. -/
def Guarantees (turn : Side) (pay : Nat → Own → Reply → Score) (forever q : Score) : Prop :=
  ∃ plan : Option (Nat × Own), ∀ response : Nat → Reply,
    AsGood turn (match plan with
      | none => forever
      | some (n, a) => pay n a (response n)) q

theorem collapse (turn : Side) (pay : Nat → Own → Reply → Score) (forever q : Score)
    (loss : ∀ n a r, AsGood turn (pay n a r) (pay (n+1) a r)) :
    Guarantees turn pay forever q ↔
      (∃ a, ∀ r, AsGood turn (pay 0 a r) q) ∨ AsGood turn forever q := by
  constructor
  · rintro ⟨plan, works⟩
    cases plan with
    | none => exact Or.inr (works (fun _ => Classical.choice ‹Nonempty Reply›))
    | some choice =>
      obtain ⟨n,a⟩ := choice
      obtain ⟨_,rfl,dominates⟩ := finite_laps turn (fun k r => pay k a r) (fun k => loss k a) n
      exact Or.inl ⟨a, fun r => asGood_trans turn (dominates r) (works (fun _ => r))⟩
  · rintro (⟨a, works⟩ | works)
    · exact ⟨some (0,a), fun response => works (response 0)⟩
    · exact ⟨none, fun _ => works⟩

def preferred (turn : Side) (exit forever : Score) : Score :=
  match turn with
  | .defense => if exit ≤ forever then forever else exit
  | .attack => if exit ≤ forever then exit else forever

private theorem preferred_iff (turn : Side) (exit forever q : Score) :
    AsGood turn (preferred turn exit forever) q ↔
      AsGood turn exit q ∨ AsGood turn forever q := by
  cases turn <;> simp only [AsGood, preferred] <;> split <;> grind

/-- Given the guaranteed value of the exit and a score for playing forever,
dominated finite delays give a unique entry score on the full Ko scale.
Computing it requires a single score comparison. -/
theorem unique_entry (turn : Side) (pay : Nat → Own → Reply → Score) (exit forever : Score)
    (exitRank : ∀ q, (∃ a, ∀ r, AsGood turn (pay 0 a r) q) ↔ AsGood turn exit q)
    (loss : ∀ n a r, AsGood turn (pay n a r) (pay (n+1) a r)) :
    ∀ v, (∀ q, Guarantees turn pay forever q ↔ AsGood turn v q) ↔ v = preferred turn exit forever := by
  have spec (q) : Guarantees turn pay forever q ↔ AsGood turn (preferred turn exit forever) q := by
    rw [collapse turn pay forever q loss, exitRank, preferred_iff]
  intro v
  constructor
  · intro hv
    have h₁ := (spec v).mp ((hv v).mpr (asGood_refl turn v))
    have h₂ := (hv _).mp ((spec _).mpr (asGood_refl turn _))
    cases turn <;> exact Std.le_antisymm (by assumption) (by assumption)
  · rintro rfl
    exact spec

/-- Traditional nonzero drift adjudication from the losing party's view. -/
def lossOutcome : Side → Score
  | .defense => InfinitePass.Value.dead.score
  | .attack => InfinitePass.Value.alive.score

/-- When the controller also loses perpetual repetition, the value is exactly
the available exit. This covers *all* Ko scores on the project's order. -/
theorem exit_if_perpetual_loss (turn : Side) (pay : Nat → Own → Reply → Score) (exit : Score)
    (exitRank : ∀ q, (∃ a, ∀ r, AsGood turn (pay 0 a r) q) ↔ AsGood turn exit q)
    (loss : ∀ n a r, AsGood turn (pay n a r) (pay (n+1) a r)) (v : Score) :
    (∀ q, Guarantees turn pay (lossOutcome turn) q ↔ AsGood turn v q) ↔ v = exit := by
  rw [unique_entry turn pay exit (lossOutcome turn) exitRank loss v]
  have eq : preferred turn exit (lossOutcome turn) = exit := by
    induction exit using Quotient.inductionOn with
    | _ x => cases turn <;> cases x <;> rfl
  rw [eq]

section Example

/-- Abstract exit choice: each lap adds one attack pass before the same Ko. -/
private def delayedKo (n : Nat) (_ _ : Unit) : Score :=
  (InfinitePass.Value.ko ⟨-(n : Int), 0⟩ ⟨List.replicate n (.once .attack), []⟩).score

private theorem loss_per_lap (n : Nat) (a r : Unit) :
    AsGood .defense (delayedKo n a r) (delayedKo (n+1) a r) := by
  have drop : compare (-((n : Int)+1)) (-(n : Int)) = .lt :=
    Int.compare_eq_lt.mpr (by omega)
  change (InfinitePass.Value.compare (.ko _ _) (.ko _ _)).isLE = true
  simp [InfinitePass.Value.compare, Resources.compare, drop]

/-- Identical finite plays and losses; changing only the score of actually
staying forever changes the entry value from an ordinary Ko to Alive. -/
theorem forever_matters :
    let k := delayedKo 0 () ()
    (∀ q, Guarantees .defense delayedKo InfinitePass.Value.dead.score q ↔ q ≤ k) ∧
    (∀ q, Guarantees .defense delayedKo InfinitePass.Value.alive.score q ↔ q ≤ InfinitePass.Value.alive.score) := by
  intro k
  have exitRank (q) :
      (∃ a, ∀ r, AsGood .defense (delayedKo 0 a r) q) ↔ AsGood .defense k q :=
    ⟨fun ⟨a,h⟩ => h (), fun h => ⟨(), fun _ => h⟩⟩
  constructor
  · exact (unique_entry .defense delayedKo k _ exitRank loss_per_lap k).mpr rfl
  · exact (unique_entry .defense delayedKo k _ exitRank loss_per_lap _).mpr rfl

end Example

end Golver.GameModel.VoluntaryCycle
