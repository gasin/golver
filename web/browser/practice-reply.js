// A path consists of SGF coordinates and null for pass. The caller must
// evaluate the whole path from the original setup, including ko history.
import { compareValues } from './initial-values.js';

export function bestMoves(position) {
  const { result, initial } = position;
  if (!['Alive', 'Dead', 'Ko'].includes(result) || !Array.isArray(initial)
      || (position.legal_moves && position.legal_moves.length !== initial.length)
      || initial.some(([, value]) => !['Alive', 'Dead', 'Ko'].includes(value?.result))) {
    throw new Error('Incomplete move evaluation');
  }
  if (position.legal_moves) {
    const seen = new Set(initial.map(([move]) => move === 'pass' ? null : move));
    if (seen.size !== initial.length || !position.legal_moves.every(move => seen.has(move))) {
      throw new Error('Inconsistent move evaluation');
    }
  }
  const moves = initial.filter(([, v]) => compareValues(v, position) === 0).map(([m]) => m === 'pass' ? null : m);
  if (initial.length && !moves.length) throw new Error('No move preserves the value');
  return moves;
}

// SGF points are always two letters. A pass has a distinct two-byte token.
export function historyKey(moves) {
  return moves.map(move => move ?? '--').join('');
}

// Booked moves are already ranked. After a mistake, look only for an
// immediate finish among optimal replies, without solving more branches.
export function chooseReply(best, afterMistake, endsGame) {
  if (!best.length) throw new Error('No legal reply');
  if (afterMistake && best.length > 1) {
    for (const move of best) if (endsGame(move)) return move;
  }
  return best[0];
}
