import NeutralLapLimit
import PeriodObservation

/-! End-to-end scenario on an abstract six-board Game. Every placement
advances along a ring, so none is an immediate ko recapture. It exercises
the physical transition, history reader, period learner and ordinary Ko
tie order together. It does not assert an SGF realization. -/
namespace Golver.GameModel.RecurringExamples

open Golver.PeriodLearner PeriodObservation

private def game : Game (Fin 6) 1 where
  boards := List.finRange 6
  covers := by simp
  terminal _ := none
  place b _ _ := some (b+1)

private def root : State (Fin 6) 1 := State.initial (Core.initial 0 .defense 1)

/-- Across the ten alternating turns the four passes are D,D,A,A.
The other six actions are ordinary placements around the ring. -/
private def moves (k : Nat) : Move 1 :=
  if k%10 = 0 ∨ k%10 = 2 ∨ k%10 = 5 ∨ k%10 = 7 then .pass else .play 0

private def runAt (k : Nat) := ContinuingPlay.run game root moves k

private def observed (k : Nat) : InfinitePass.Score :=
  match runAt k with
  | some u => grade .zero (fun _ => .alive) InfinitePass.Value.dead.score u
  | none => InfinitePass.Value.dead.score

private def guessAt (k : Nat) : Option Span :=
  match runAt k with
  | some (.next s) => guess (fun i =>
      let e := s.history[i]?.getD ⟨s.core,s.resources,.pass⟩
      (e.core,e.move)) s.history.length
  | _ => none

private def atRootWithoutCost (k : Nat) : Bool :=
  match runAt k with
  | some (.next s) => decide (s.core = root.core ∧ s.resources = .zero)
  | _ => false

theorem return_without_drift :
    atRootWithoutCost 10 = true ∧ atRootWithoutCost 20 = true ∧ atRootWithoutCost 30 = true := by decide +kernel

set_option maxRecDepth 10000 in
/-- At cut ten the inferred block has length ten, so the confirmed-period
branch cannot use it yet. The current physical core has returned, and its
actual previous visit already votes for Ko instead of the provisional Dead. -/
theorem witnessed_before_confirmation :
    guessAt 10 = some ⟨0,9⟩ ∧ observed 10 = (NeutralLapLimit.outcome 1).score := by
  refine ⟨?_, Std.le_antisymm ?_ ?_⟩ <;> decide +kernel

set_option maxRecDepth 10000 in
theorem recognized_period :
    guessAt 11 = some ⟨0,9⟩ ∧ guessAt 21 = some ⟨0,9⟩ ∧ guessAt 31 = some ⟨0,9⟩ := by
  decide +kernel

set_option maxRecDepth 10000 in
theorem records_all_laps :
    observed 11 = (NeutralLapLimit.outcome 1).score ∧
    observed 21 = (NeutralLapLimit.outcome 2).score ∧
    observed 31 = (NeutralLapLimit.outcome 3).score := by
  refine ⟨Std.le_antisymm ?_ ?_,Std.le_antisymm ?_ ?_,Std.le_antisymm ?_ ?_⟩ <;> decide +kernel

end Golver.GameModel.RecurringExamples
