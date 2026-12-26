export function moveEvaluation(preview, value, defense) {
  const loss = defense ? 'Dead' : 'Alive';
  if (value === loss) return 'loss';
  // With incomplete analysis only a win can already be called a best move.
  const best = preview.initial == null ? (defense ? 'Alive' : 'Dead')
    : preview.result === 'Ko' && preview.ko ? `Ko(${preview.ko.join(',')})` : preview.result;
  if (value === best) return 'best';
  if (value.startsWith('Ko(')) return 'ko';
}
