#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
if (( $# > 1 )) || [[ $# == 1 && $1 != --slow ]]; then
  echo "usage: scripts/check-lean.sh [--slow]" >&2
  exit 2
fi
mode=${1:-}
model_build=$(mktemp -d)
trap 'rm -rf -- "$model_build"' EXIT
export LEAN_PATH="$model_build${LEAN_PATH:+:$LEAN_PATH}"

lean -DwarningAsError=true lean/LifeDeathCore.lean
for module in GameModel InfinitePass; do
  options=(-DwarningAsError=true --root=lean -o "$model_build/$module.olean")
  if [[ $mode == --slow ]]; then options+=(-c "$model_build/$module.c"); fi
  lean "${options[@]}" "lean/$module.lean"
done
wait_modules=(WaitOrder WaitAdjudication OutcomeScore WaitHistory WaitBoard WaitRevisit WaitCoreBound
              WaitMinimax WaitComposition WaitTurns WaitStrategies WaitCompile WaitExamples WaitAttackDuty WaitSolution
              PhysicalPlay PlayableMoves PlayNormalization OrderedPlay PlayContinuation OrderedPlayExamples
              NestedCycles ResourcePump ContinuingPlay KoCycleCost CycleDominance VoluntaryCycle)
for module in "${wait_modules[@]}"; do
  lean -DwarningAsError=true --root=lean -o "$model_build/$module.olean" "lean/$module.lean"
done
omega_modules=(OmegaFix OmegaArena OmegaOperator OmegaStrategy OmegaWinning OmegaLosing
               OmegaGame OmegaOutcome OmegaRank OmegaExamples GoArena GoRank InitialValuation
               ResourceBudget FundedArena FundedConsumption FundedValue BudgetProfile
               GuardedArena TraceFunding GuardedTrace GuardedValue GuardedExamples GuardedDepletion)
for module in "${omega_modules[@]}"; do
  lean -DwarningAsError=true --root=lean -o "$model_build/$module.olean" "lean/$module.lean"
done
continuing_modules=(BuchiReach InfiniteBuchi HistoryArena ScoreLimit NeutralLapLimit
                    PeriodLearner PeriodObservation ThresholdQuotient GeneralValuation
                    RecurringExamples DriftMonitorLimit OneSidedRecurrence)
for module in "${continuing_modules[@]}"; do
  lean -DwarningAsError=true --root=lean -o "$model_build/$module.olean" "lean/$module.lean"
done
fixture_options=(-DwarningAsError=true --root=lean -o "$model_build/GameModelFixtures.olean")
if [[ $mode == --slow ]]; then
  lean "${fixture_options[@]}" -c "$model_build/GameModelFixtures.c" lean/GameModelFixtures.lean
  leanc -O2 -o "$model_build/check" "$model_build/GameModel.c" "$model_build/InfinitePass.c" "$model_build/GameModelFixtures.c"
  "$model_build/check" --slow
else
  lean "${fixture_options[@]}" --run lean/GameModelFixtures.lean
fi
lean -DwarningAsError=true --root=lean lean/GuardedFixtureChecks.lean
