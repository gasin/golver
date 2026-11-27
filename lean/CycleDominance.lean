import WaitOrder

namespace Golver.GameModel.CycleDominance

open InfinitePass (Score)

/-- A weak comparison from the point of view of the player choosing the option. -/
def AsGood : Side → Score → Score → Prop
  | .defense, x, y => y ≤ x
  | .attack, x, y => x ≤ y

theorem asGood_refl (turn : Side) (q : Score) : AsGood turn q q := by
  cases turn <;> exact Std.le_refl _

theorem asGood_trans (turn : Side) {a b c : Score}
    (ab : AsGood turn a b) (bc : AsGood turn b c) : AsGood turn a c := by
  cases turn with
  | defense => exact Std.le_trans bc ab
  | attack => exact Std.le_trans ab bc

variable {Choice Reply : Type}

/-- Choices are legal options or complete policies of the same player. Replies
index the opponent's possible responses. To cover a choice, one retained
replacement must work against *all* replies, including deviations inside a
proposed cycle. The replacement may not depend on the reply. -/
def Covers (turn : Side) (score : Choice → Reply → Score) (keep : Choice → Prop) : Prop :=
  ∀ a, ∃ k, keep k ∧ ∀ r, AsGood turn (score k r) (score a r)

theorem kept_exists {turn : Side} {score : Choice → Reply → Score} {keep : Choice → Prop}
    (cover : Covers turn score keep) (legal : Choice) : ∃ k, keep k := by
  obtain ⟨k, hk, _⟩ := cover legal
  exact ⟨k, hk⟩

/-- Restricting the chooser to retained options preserves both players'
guaranteed thresholds. Finite and infinite continuations can both be assigned
scores. This statement neither computes nor assumes optimal strategies. -/
theorem thresholds_unchanged (turn : Side) (score : Choice → Reply → Score)
    (keep : Choice → Prop) (cover : Covers turn score keep) (q : Score) :
    ((∃ a, ∀ r, AsGood turn (score a r) q) ↔
      (∃ k, keep k ∧ ∀ r, AsGood turn (score k r) q)) ∧
    ((∃ r, ∀ a, AsGood turn q (score a r)) ↔
      (∃ r, ∀ k, keep k → AsGood turn q (score k r))) := by
  constructor
  · constructor
    · rintro ⟨a, good⟩
      obtain ⟨k, hk, better⟩ := cover a
      exact ⟨k, hk, fun r => asGood_trans turn (better r) (good r)⟩
    · rintro ⟨k, _, good⟩
      exact ⟨k, good⟩
  · constructor
    · rintro ⟨r, bound⟩
      exact ⟨r, fun k _ => bound k⟩
    · rintro ⟨r, bound⟩
      refine ⟨r, fun a => ?_⟩
      obtain ⟨k, hk, better⟩ := cover a
      exact asGood_trans turn (bound k hk) (better r)

/-- If the chooser can take the same exit after any finite number of laps,
and every additional lap is weakly worse on every reply, exiting immediately
covers all those options. Continuing forever needs its own comparison. -/
theorem finite_laps (turn : Side) (score : Nat → Reply → Score)
    (loss : ∀ n r, AsGood turn (score n r) (score (n + 1) r)) :
    Covers turn score (· = 0) := by
  intro n
  refine ⟨0, rfl, fun r => ?_⟩
  induction n with
  | zero => exact asGood_refl turn _
  | succ n ih => exact asGood_trans turn ih (loss n r)

end Golver.GameModel.CycleDominance
