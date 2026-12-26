import { bestMoves } from './practice-reply.js';
import { orderedInitialValues } from './initial-values.js';
import { moveEvaluation } from './move-evaluation.js';

// Practice must know every optimal reply before grading. Analysis can display
// proven moves even when the search stopped before completing the table.
export function evaluatedMoves(state, defender, analyze) {
  const best = analyze ? undefined : bestMoves(state);
  const defending = state.turn === defender;
  const initial = state.initial ?? orderedInitialValues(state.initial_progress ?? [], defending);
  const marks = new Map(initial.map(([point, score]) =>
    [point, moveEvaluation(state, score, defending)]));
  return { best, initial, marks, incomplete: state.initial == null };
}
