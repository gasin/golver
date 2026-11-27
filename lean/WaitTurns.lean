import WaitComposition

/-!
Per-turn observations of a wait. The exit test examines the proposed plays and
all preceding passes directly, before either stream is summarized by a stopping time.
-/
namespace Golver.GameModel.WaitTurns

open WaitMinimax WaitComposition

/-- At an available wait exit the player can choose play/pass anew on each own turn. -/
def RawDecision : Stage α → Side → Type
  | .board .attack, .attack | .board .defense, .defense => Bool
  | .board .attack, .defense | .board .defense, .attack => Unit
  | .wait _ _, _ => Nat → Bool
  | .onlyExit _ .attack _, .attack | .onlyExit _ .defense _, .defense => Nat → Bool
  | .onlyExit _ .attack _, .defense | .onlyExit _ .defense _, .attack => Unit
  | .noExit _, _ => Unit

private def passes (s : Nat → Bool) (n : Nat) : Prop :=
  ∀ k, k < n → s k = false

private def rawWait (turn : Side) (f : α) (a d : Nat → Bool) : Branch α → Prop
  | .left n => Represents a (some n) ∧ passes d (if turn = .attack then n else n+1)
  | .right n => Represents d (some n) ∧ passes a (if turn = .defense then n else n+1)
  | .forever x => x = f ∧ Represents a none ∧ Represents d none

private def rawOnly (side : Side) (f : α) (stream : Nat → Bool) : Branch α → Prop
  | .left n => side = .attack ∧ Represents stream (some n)
  | .right n => side = .defense ∧ Represents stream (some n)
  | .forever x => x = f ∧ Represents stream none

/-- To exit on the mover's own turn number n, both players must have passed
every earlier opportunity. The side moving second has already seen its opponent's
turn numbered n. After arbitrarily many finite passes the round is still recorded. -/
def RawBranch : (s : Stage α) → RawDecision s .attack → RawDecision s .defense → Branch α → Prop
  | .board .attack, true, _, out | .board .defense, _, true, out => out = .left 0
  | .board .attack, false, _, out | .board .defense, _, false, out => out = .right 0
  | .wait turn f, a, d, out => rawWait turn f a d out
  | .onlyExit _ .attack f, a, _, out => rawOnly .attack f a out
  | .onlyExit _ .defense f, _, d, out => rawOnly .defense f d out
  | .noExit f, _, _, out => out = .forever f

private noncomputable def stopOf (s : Nat → Bool) : Stop :=
  Classical.choose (policy_has_stop s)

private theorem represents_stopOf (s : Nat → Bool) : Represents s (stopOf s) :=
  Classical.choose_spec (policy_has_stop s)

private theorem represents_iff_stopOf (s : Nat → Bool) (t : Stop) :
    Represents s t ↔ stopOf s = t := by
  exact ⟨fun h => stop_is_unique (represents_stopOf s) h, fun e => e ▸ represents_stopOf s⟩

private def notYet (s : Stop) (n : Nat) : Prop :=
  match s with
  | none => True
  | some i => n ≤ i

private theorem passes_iff_notYet (s : Nat → Bool) (n : Nat) :
    passes s n ↔ notYet (stopOf s) n := by
  have h := represents_stopOf s
  cases e : stopOf s with
  | none =>
    rw [e] at h
    exact ⟨fun _ => trivial, fun _ k _ => h k⟩
  | some i =>
    rw [e] at h
    obtain ⟨hi, pre⟩ := h
    change (∀ k, k < n → s k = false) ↔ n ≤ i
    constructor
    · intro hpass
      by_cases hni : n ≤ i
      · exact hni
      · have := hpass i (by omega)
        simp_all
    · intro hn k hk
      exact pre k (by omega)

private def pulse (t : Stop) (n : Nat) : Bool := decide (t = some n)

private theorem stopOf_pulse (t : Stop) : stopOf (pulse t) = t := by
  apply (represents_iff_stopOf _ _).1
  cases t with
  | none => simp [Represents, pulse]
  | some n => simp [Represents, pulse]; omega

noncomputable def compressDecision : (s : Stage α) → (p : Side) → RawDecision s p → Decision s p
  | .wait _ _, _, stream | .onlyExit _ .attack _, .attack, stream
      | .onlyExit _ .defense _, .defense, stream => stopOf stream
  | .board .attack, .attack, b | .board .defense, .defense, b => b
  | .board .attack, .defense, _ | .board .defense, .attack, _
      | .onlyExit _ .attack _, .defense, _ | .onlyExit _ .defense _, .attack, _ | .noExit _, _, _ => ()

def expandDecision : (s : Stage α) → (p : Side) → Decision s p → RawDecision s p
  | .wait _ _, _, t | .onlyExit _ .attack _, .attack, t | .onlyExit _ .defense _, .defense, t => pulse t
  | .board .attack, .attack, b | .board .defense, .defense, b => b
  | .board .attack, .defense, _ | .board .defense, .attack, _
      | .onlyExit _ .attack _, .defense, _ | .onlyExit _ .defense _, .attack, _ | .noExit _, _, _ => ()

theorem compress_expand (s : Stage α) (p : Side) (d : Decision s p) :
    compressDecision s p (expandDecision s p d) = d := by
  cases s with
  | board t | onlyExit first t f =>
    cases t <;> cases p <;> first | rfl | exact stopOf_pulse _ | exact Subsingleton.elim _ _
  | wait t f => exact stopOf_pulse _
  | noExit => cases p <;> cases d <;> rfl

private theorem rawWait_iff (t : Side) (f : α) (a d : Nat → Bool) (out : Branch α) :
    rawWait t f a d out ↔ out = choose (.wait t f) (stopOf a) (stopOf d) := by
  cases out <;> simp only [rawWait, represents_iff_stopOf, passes_iff_notYet]
    <;> cases h : stopOf a <;> cases j : stopOf d <;> cases t
    <;> simp [choose, firstExit, notYet] <;> grind

private theorem rawOnly_attack (first : Side) (f : α) (a : Nat → Bool) (out : Branch α) :
    rawOnly .attack f a out ↔ out = choose (.onlyExit first .attack f) (stopOf a) () := by
  cases out <;> simp only [rawOnly, represents_iff_stopOf] <;> cases stopOf a <;> simp [choose, eq_comm]

private theorem rawOnly_defense (first : Side) (f : α) (d : Nat → Bool) (out : Branch α) :
    rawOnly .defense f d out ↔ out = choose (.onlyExit first .defense f) () (stopOf d) := by
  cases out <;> simp only [rawOnly, represents_iff_stopOf] <;> cases stopOf d <;> simp [choose, eq_comm]

/-- The stream semantics determines the same side *and the same exit round*
as normalized stopping times, and the same perpetual wait if neither side plays. -/
theorem rawBranch_iff (s : Stage α) (a : RawDecision s .attack) (d : RawDecision s .defense)
    (out : Branch α) : RawBranch s a d out ↔
      out = choose s (compressDecision s .attack a) (compressDecision s .defense d) := by
  cases s with
  | board turn => cases turn with
    | attack => cases a <;> rfl
    | defense => cases d <;> rfl
  | wait t f => exact rawWait_iff t f a d out
  | onlyExit first turn f => cases turn with
    | attack => exact rawOnly_attack first f a out
    | defense => exact rawOnly_defense first f d out
  | noExit => rfl

end Golver.GameModel.WaitTurns
