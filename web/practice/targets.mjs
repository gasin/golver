// Match the generator's setup. The original comparison target comes first,
// followed by the first SGF coordinate of every other initial black chain.
import assert from 'node:assert/strict';

export function blackChains(board, size, target) {
  const remaining = new Set(board.flatMap((p, i) => p?.color === 'B' ? [i] : []));
  const chains = [];
  while (remaining.size) {
    const stones = [];
    const queue = [remaining.values().next().value];
    for (const i of queue) {
      if (!remaining.delete(i)) continue;
      const x = i % size, y = Math.floor(i / size);
      stones.push(String.fromCharCode(97+x, 97+y));
      if (x) queue.push(i-1);
      if (x+1 < size) queue.push(i+1);
      queue.push(i-size, i+size);
    }
    chains.push(stones.includes(target) ? target : stones.sort()[0]);
  }
  assert(chains.includes(target));
  return [target, ...chains.filter(p => p !== target).sort()];
}
