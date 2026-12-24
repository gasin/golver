// Build-time only. read(path) returns *all* optimal moves, or [] at a terminal.
// Paths alternate player and automatic moves, starting with the player.
import { historyKey } from '../browser/practice-reply.js';

function moveOrder(move) {
  return move === null ? Infinity : move.charCodeAt(1) * 256 + move.charCodeAt(0);
}

function compareRuns(a, b) {
  return b.forced - a.forced || a.width - b.width || 0;
}

function comparePlans(a, b) {
  const order = compareRuns(a, b);
  if (order) return order;
  // At equal width, compare every correct continuation, hardest first.
  for (let i = 0; i < a.profile.length; i++) {
    const delta = compareRuns(a.profile[i], b.profile[i]);
    if (delta) return delta;
  }
  return passes(a.path) - passes(b.path) || comparePaths(a.path, b.path);
}

function comparePaths(a, b) {
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    if (a[i] !== b[i]) return moveOrder(a[i]) - moveOrder(b[i]);
  }
  return a.length - b.length;
}

// Start after a player move. Only width-one paths can extend this run.
// Keep divergent histories separate even if they reach the same board.
function runAfter(prefix, read, branch) {
  let paths = [prefix];
  for (let forced = 0; ; forced++) {
    let width = Infinity;
    const tied = [];
    function consider(path, moves) {
      const count = moves.length || Infinity;
      if (count < width) {
        width = count;
        tied.length = 0;
      }
      if (count === width) tied.push({path, moves});
    }
    for (const path of paths) {
      const replies = read(path);
      if (!replies.length) consider(path, []);
      for (const reply of replies) {
        const next = [...path, reply];
        consider(next, read(next));
      }
    }
    if (width === 1) {
      paths = tied.map(({path, moves}) => [...path, moves[0]]);
      continue;
    }
    const plans = tied.map(({path, moves}) => {
      const profile = branch
        ? moves.map(move => runAfter([...path, move], read, false)).sort(compareRuns)
        : [];
      return {path, forced, width, profile};
    });
    return plans.sort(comparePlans)[0];
  }
}

// Store only the selected paths. On automatic turns the selected reply
// comes first, followed by the other optimal moves for the hint button.
export function planReplies(evaluate) {
  const cache = new Map();
  function read(path) {
    const key = historyKey(path);
    if (!cache.has(key)) cache.set(key, evaluate(path));
    return cache.get(key);
  }
  const opening = read([]);
  if (opening.length !== 1) throw new Error('Expected a unique opening');
  const run = runAfter(opening, read, true);
  const book = {};
  for (const {path} of [run, ...run.profile]) {
    for (let i = 0; i <= path.length; i++) {
      const prefix = path.slice(0, i);
      const best = read(prefix);
      if (i < path.length && !best.includes(path[i])) throw new Error('Invalid plan');
      book[historyKey(prefix)] = i % 2 && best.length
        ? [path[i], ...best.filter(m => m !== path[i])]
        : best;
    }
  }
  return {book, run, reads: cache.size};
}

function passes(line) {
  return line.filter(move => move === null).length;
}

// On correct lines the worker always plays the first ranked reply. Try
// every correct player move breadth-first, even beyond the second choice.
export function shortestLine(book, read, isTerminal) {
  let paths = [[]];
  for (;;) {
    const finished = paths.filter(path => {
      const stored = book[historyKey(path)];
      return stored ? !stored.length : isTerminal(path);
    });
    if (finished.length) return finished.sort((a, b) => passes(a) - passes(b))[0];
    paths = paths.flatMap(path => {
      const best = book[historyKey(path)] ?? read(path);
      if (!best.length) throw new Error('Missing optimal continuation');
      const moves = path.length % 2 ? best.slice(0, 1) : best;
      return moves.map(move => [...path, move]);
    });
  }
}

export function practiceOrder(positions) {
  return positions.map(position => {
    const {value, shortest} = position.plan;
    return {position, priority: value.result === 'Ko' ? passes(shortest) : -1, plies: shortest.length};
  }).sort((a, b) => a.priority - b.priority || a.plies - b.plies)
    .map(entry => entry.position);
}
