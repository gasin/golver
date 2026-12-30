import { compareValues } from './initial-values.js';

export function moveEvaluation(preview, value, defense) {
  const loss = defense ? 'Dead' : 'Alive';
  if (value.result === loss) return 'loss';
  // During a partial search only an outright win is known to be optimal.
  if (preview.initial == null) {
    if (value.result === (defense ? 'Alive' : 'Dead')) return 'best';
  } else if (compareValues(value, preview) === 0) {
    return 'best';
  }
  if (value.result === 'Ko') return 'ko';
}
