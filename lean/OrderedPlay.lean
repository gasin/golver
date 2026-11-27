import OutcomeScore
import PhysicalPlay
import PlayNormalization
import PlayableMoves
import WaitCompile

/-! Path payoffs before either player optimizes. Legal streams may choose any
placement or pass. A finite ending ignores the unused rest of its stream. -/
namespace Golver.GameModel.OrderedPlay

open PhysicalPlay
variable {B : Type} {n : Nat}

/-- The argument is the canonical entry of the final permanent wait.
The result uses half-pass units, as do embedded ordinary payoffs. -/
abbrev Adjudication (B : Type) (n : Nat) := InfinitePass.State B n → InfinitePass.Value

variable [DecidableEq B]

def payoff (external : Resources) (judge : Adjudication B n) :
    Ending B n → InfinitePass.Score
  | .board result => (OutcomeScore.embed (.ofBoardResult result)).score
  | .mixed state earlier => (OutcomeScore.embed
      (InfinitePass.repeatAt external (PlayNormalization.canonical state) earlier)).score
  | .permanent state => (judge (PlayNormalization.permanent state)).score

/-- The observation is defined through the physical stream, not by assigning
a value to an arbitrary finite prefix or assuming that players play optimally. -/
def HasScore (g : Game B n) (external : Resources) (judge : Adjudication B n)
    (state : State B n) (moves : Nat → Move n) (q : InfinitePass.Score) : Prop :=
  ∃ z, Ends g state moves z ∧ payoff external judge z = q

/-- At every physically reached mixed ending, scoring the raw trace by its
first match and scoring the canonical state give the same payoff. Accounting
is automatic for the usual root with empty history and zero balance. -/
theorem mixed_score_from_history {g : Game B n} {s t : State B n} {moves : Nat → Move n}
    {first : HistoryEntry B n} {initial : Resources}
    (accounted : Accounted initial s) (external : Resources) (judge : Adjudication B n)
    (ending : Ends g s moves (.mixed t first)) :
    (WaitRevisit.physicalMixed (PlayNormalization.pieces t.history) t.core initial external).map
      (fun v => (OutcomeScore.embed v).score) = some (payoff external judge (.mixed t first)) := by
  have h := PlayNormalization.mixed_score t initial external first
    (mixed_balance accounted ending) (ends_mixed ending).2.2
  rw [h.2]
  rfl

/-- Every legal complete play, including the infinite ones, has exactly one
ordered score. The terminal convention can vary with the normalized history. -/
theorem unique_score (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n) (state : State B n)
    (moves : Nat → Move n) (legal : Legal g state moves) :
    ∃ q, HasScore g external judge state moves q ∧
      ∀ r, HasScore g external judge state moves r → r = q := by
  obtain ⟨z, hz, unique⟩ := ends_unique g changes state moves legal
  refine ⟨payoff external judge z, ⟨z, hz, rfl⟩, ?_⟩
  rintro r ⟨other, ho, rfl⟩
  rw [unique other ho]

/-- The total score function is mathematical: an arbitrary move stream need
not reveal in finite time whether anyone will ever leave its current wait. -/
noncomputable def score (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n) (state : State B n)
    (play : { moves : Nat → Move n // Legal g state moves }) : InfinitePass.Score :=
  Classical.choose (unique_score g changes external judge state play.val play.property)

theorem hasScore_iff (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n) (state : State B n)
    (play : { moves : Nat → Move n // Legal g state moves }) (q : InfinitePass.Score) :
    HasScore g external judge state play.val q ↔ q = score g changes external judge state play := by
  have h := Classical.choose_spec (unique_score g changes external judge state play.val play.property)
  exact ⟨h.2 q, fun eq => eq ▸ h.1⟩

/-- A single scale compares every pair of plays; different paths may tie. -/
theorem comparable (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (judge : Adjudication B n) (state : State B n)
    (p q : { moves : Nat → Move n // Legal g state moves }) :
    let rank := score g changes external judge state
    rank p ≤ rank q ∨ rank q ≤ rank p :=
  Std.le_total

/-- Attainable outcome classes at a fixed state, including outcomes of
suboptimal choices by either player. -/
def Attainable (g : Game B n) (external : Resources) (judge : Adjudication B n)
    (state : State B n) := { q : InfinitePass.Score //
      ∃ moves, Legal g state moves ∧ HasScore g external judge state moves q }

variable {g : Game B n} {external : Resources} {judge : Adjudication B n} {state : State B n}
local notation "Results" => Attainable g external judge state

instance : LE Results where le a b := a.val ≤ b.val
instance : DecidableRel (α := Results) (· ≤ ·) := fun a b =>
  inferInstanceAs (Decidable (a.val ≤ b.val))
instance : Std.IsLinearOrder Results where
  le_refl a := Std.le_refl a.val
  le_trans _ _ _ := Std.le_trans (α := InfinitePass.Score)
  le_antisymm _ _ ab ba := Subtype.ext (Std.le_antisymm ab ba)
  le_total _ _ := Std.le_total (α := InfinitePass.Score)

noncomputable def resultOf (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (p : { moves : Nat → Move n // Legal g state moves }) : Results :=
  ⟨score g changes external judge state p, p.val, p.property,
    (hasScore_iff g changes external judge state p _).2 rfl⟩

theorem every_result_realized (changes : ∀ b, WaitBoard.PlacingChanges g b) (r : Results) :
    ∃ p, resultOf changes p = r := by
  obtain ⟨moves, legal, attained⟩ := r.property
  refine ⟨⟨moves, legal⟩, Subtype.ext ?_⟩
  exact ((hasScore_iff g changes external judge state ⟨moves, legal⟩ r.val).1 attained).symm

theorem attainable_nonempty (changes : ∀ b, WaitBoard.PlacingChanges g b) : Nonempty Results :=
  ⟨resultOf changes ⟨_, PlayableMoves.always_pass_legal g state⟩⟩

/-- From any full state, every complete sequence of the three legal action
kinds receives exactly one rank, and any two such ranks are comparable. The
bilateral rule applies the mean when both best board exits are Ko; the supplied
convention covers the remaining waits. None of the path choices must be best. -/
theorem all_actions_ranked (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (fallback : Adjudication B n) (s : State B n) :
    let settle := WaitCompile.bilateralAt g changes external fallback
    let Plays := { acts : Nat → PlayableMoves.Action n // PlayableMoves.LegalActions g s acts }
    ∃ rank : Plays → InfinitePass.Score,
      (∀ p q, HasScore g external settle s (fun k => (p.val k).move) q ↔ q = rank p) ∧
      (∀ p r, rank p ≤ rank r ∨ rank r ≤ rank p) := by
  let rank := fun p : { acts : Nat → PlayableMoves.Action n // PlayableMoves.LegalActions g s acts } =>
    score g changes external (WaitCompile.bilateralAt g changes external fallback) s
      ⟨fun k => (p.val k).move, p.property.1⟩
  refine ⟨rank, ?_, fun _ _ => Std.le_total⟩
  intro p q
  exact hasScore_iff g changes external _ s ⟨fun k => (p.val k).move, p.property.1⟩ q

end Golver.GameModel.OrderedPlay
