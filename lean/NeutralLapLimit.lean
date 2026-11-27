import ScoreLimit

/-! An abstract one-player stopping choice. The defender can exit after any
number of neutral laps, or stay forever. This is an example in the actual
Ko score order; it does not assert that a stone position realizes the menu. -/
namespace Golver.GameModel.NeutralLapLimit

open InfinitePass

/-- Consumption labels in chronological order; ordinary moves between them are
omitted. Two defense and two attack passes have zero resource difference. -/
def block : List PassConsumption := [.once .defense, .once .defense, .once .attack, .once .attack]

def lapPasses : Nat → List PassConsumption
  | 0 => []
  | n+1 => lapPasses n ++ block

private theorem block_first (n : Nat) : lapPasses (n+1) = block ++ lapPasses n := by
  induction n with
  | zero => simp [lapPasses]
  | succ n ih =>
    change (lapPasses (n+1) ++ block) = block ++ (lapPasses n ++ block)
    rw [ih, List.append_assoc]

def outcome (n : Nat) : InfinitePass.Value := .ko .zero ⟨lapPasses n, []⟩

theorem next_strict (n : Nat) : (outcome (n+1)).compare (outcome n) = .gt := by
  have cmp : comparePasses (lapPasses (n+1)) (lapPasses n) = .gt := by
    simpa only [lapPasses, List.append_nil] using
      (comparePasses_common_prefix (lapPasses n) block []).trans (show comparePasses block [] = .gt by simp [block, comparePasses]; rfl)
  simp only [outcome,InfinitePass.Value.compare,Std.ReflCmp.compare_self (cmp := Resources.compare),cmp]
  rfl

private theorem not_le_next (n : Nat) : ¬ (outcome (n+1)).score ≤ (outcome n).score := by
  change ¬ ((outcome (n+1)).compare (outcome n)).isLE = true
  rw [next_strict]; decide

/-- What can be guaranteed by the sole chooser, including the option never
to exit. Against a dummy opponent this is precisely the usual threshold test. -/
def reaches (forever q : Score) : Prop :=
  q ≤ forever ∨ ∃ n, q ≤ (outcome n).score

/-- The complete condition on the still-unspecified infinite payoff. An
ordinary ranking exists exactly when staying forever is at least as good
as every finite exit. The one-player state's value then equals that payoff. -/
theorem ranked_iff (forever v : Score) :
    (∀ q, q ≤ v ↔ reaches forever q) ↔
      (∀ n, (outcome n).score ≤ forever) ∧ v = forever := by
  constructor
  · intro exactRank
    have every n : (outcome n).score ≤ v :=
      (exactRank _).mpr (Or.inr ⟨n, Std.le_refl _⟩)
    have ge : forever ≤ v := (exactRank _).mpr (Or.inl (Std.le_refl _))
    have le : v ≤ forever := by
      rcases (exactRank v).mp (Std.le_refl _) with h | ⟨n, h⟩
      · exact h
      · exact False.elim (not_le_next n (Std.le_trans (every (n+1)) h))
    exact ⟨fun n => Std.le_trans (every n) le, Std.le_antisymm le ge⟩
  · rintro ⟨upper,rfl⟩ q
    exact ⟨Or.inl, fun h => h.elim id (fun ⟨n, le⟩ => Std.le_trans le (upper n))⟩

/-- Assigning any fixed finite-lap score to the perpetual option, in
particular the one-lap neutral-cycle score, leaves no state score at all. -/
theorem no_rank_for_finite_lap (k : Nat) :
    ¬ ∃ v : Score, ∀ q, q ≤ v ↔ reaches (outcome k).score q := by
  rintro ⟨v,h⟩
  exact not_le_next k (((ranked_iff _ _).mp h).1 (k+1))

/-- Even on the old scale there are neutral-resource Ko upper bounds:
a third defense pass at the first disagreement is already sufficient.
Thus the upper-bound obligation alone does not justify promoting to Alive. -/
def koBound : InfinitePass.Value :=
  .ko .zero ⟨[.once .defense, .once .defense, .once .defense,
              .once .attack, .once .attack, .once .attack], []⟩

theorem finite_exits_below_ko (n : Nat) : (outcome n).compare koBound = .lt := by
  cases n with
  | zero => simp [outcome,koBound,lapPasses,InfinitePass.Value.compare,comparePasses] <;> rfl
  | succ n =>
    simp [outcome,koBound,block_first,InfinitePass.Value.compare,block,comparePasses,Side.defenderSign] <;> rfl

private theorem monotone (n m : Nat) (le : n ≤ m) : (outcome n).score ≤ (outcome m).score := by
  induction le with
  | refl => exact Std.le_refl _
  | @step k _ ih =>
    apply Std.le_trans ih
    rcases Std.le_total (a := (outcome k).score) (b := (outcome (k+1)).score) with h | h
    · exact h
    · exact (not_le_next k h).elim

/-- The extended value meets exactly the tests met after some finite number
of laps. It is below a Ko bound and cannot equal any old point score. -/
theorem genuine_ko_limit (base : Score) :
    let z := ScoreLimit.play base (fun n => (outcome n).score)
    (∀ t, z.meets t ↔ ∃ n, t.passes (outcome n).score) ∧
    z ≤ ScoreLimit.point koBound.score ∧ ∀ s, z ≠ ScoreLimit.point s := by
  intro z
  have tests := ScoreLimit.increasing base _ monotone
  refine ⟨tests, ?_, ?_⟩
  · intro t ht
    obtain ⟨n,hn⟩ := (tests t).mp ht
    apply t.upward _ hn
    change ((outcome n).compare koBound).isLE = true
    rw [finite_exits_below_ko]; rfl
  · intro s eq
    have hit : z.meets ⟨s,false⟩ := eq ▸ (show s ≤ s from Std.le_refl _)
    obtain ⟨n,ge⟩ := (tests _).mp hit
    have step : z.meets ⟨(outcome (n+1)).score,false⟩ :=
      (tests _).mpr ⟨n+1,by exact Std.le_refl _⟩
    rw [eq] at step
    exact not_le_next n (Std.le_trans step ge)

end Golver.GameModel.NeutralLapLimit
