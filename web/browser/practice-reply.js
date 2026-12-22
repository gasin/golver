// A path consists of SGF coordinates and null for pass. The caller must
// evaluate the whole path from the original setup, including ko history.
import { initialValueText } from './initial-values.js';

export function bestMoves(position) {
  const { result, initial } = position;
  if (!['Alive', 'Dead', 'Ko'].includes(result) || !Array.isArray(initial)
      || (position.legal_moves && position.legal_moves.length !== initial.length)
      || initial.some(([, value]) => value === 'Unknown')) {
    throw new Error('Incomplete move evaluation');
  }
  const value = initialValueText(position);
  const moves = initial.filter(([, v]) => v === value).map(([m]) => m === 'pass' ? null : m);
  if (initial.length && !moves.length) throw new Error('No move preserves the value');
  return moves;
}

// Each layer lists the widths at every surviving player decision at that
// depth, narrowest first. Equal preceding layers imply equal numbers of
// incoming paths. A path ending before the next decision adds no width.
function compare(a, b) {
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    if (a[i] !== b[i]) return b[i] - a[i];
  }
  return a.length - b.length;
}

function* playerLayers(path, read) {
  const moves = read(path);
  if (!moves.length) return;
  yield [moves.length];

  // Every optimal player move is accepted. Never select a player move.
  let branches = moves.map(m => replyLayers([...path, m], read));
  while (branches.length) {
    const layer = [];
    branches = branches.filter(branch => {
      const next = branch.next();
      if (!next.done) {
        for (const w of next.value.widths) layer.push(w);
      }
      return !next.done;
    });
    if (layer.length) yield layer.sort((a, b) => a - b);
  }
}

function* replyLayers(path, read, replies = read(path)) {
  let candidates = replies.map(move => ({
    move, layers: playerLayers([...path, move], read),
  }));
  while (candidates.length) {
    let widths = [];
    const tied = [];
    for (const candidate of candidates) {
      const layer = candidate.layers.next().value ?? [];
      const order = compare(layer, widths);
      if (order > 0) {
        widths = layer;
        tied.length = 0;
      }
      if (order >= 0) tied.push(candidate);
    }
    if (!widths.length) return;
    candidates = tied;
    yield { widths, moves: tied.map(c => c.move) };
  }
}

function moveOrder(move) {
  return move === null ? Infinity : move.charCodeAt(1) * 256 + move.charCodeAt(0);
}

// Black defends in the corner collection. An edited reply can give the
// player a forced win even after a mistake. Only the automatic side's own
// win can be timed by the Rust win search.
export function useWinSearch({ turn, value, best }, afterMistake) {
  const win = turn === 'B' ? 'Alive' : 'Dead';
  return !!afterMistake && best.length > 1 && value[0] === win;
}

// After a mistake, minimize the number of plies until settlement against
// every value-preserving player choice. Each lazy node belongs to one
// history and is evaluated at most once across the increasing depths.
function shortestReply(prefix, read, replies) {
  // One read compares every legal move, so cap only this tie-break.
  let readsLeft = 128;
  const path = [...prefix];
  function branch(move) {
    return { move };
  }

  function finishes(node, remaining, automatic) {
    if (!node.children && !readsLeft) return false;
    path.push(node.move);
    if (!node.children) {
      readsLeft--;
      node.children = read(path).map(branch);
    }
    const children = node.children;
    const test = child => finishes(child, remaining - 1, !automatic);
    const result = !children.length || (remaining > 0 &&
      (automatic ? children.some(test) : children.every(test)));
    path.pop();
    return result;
  }

  const candidates = replies.map(branch).sort((a, b) => moveOrder(a.move) - moveOrder(b.move));
  for (let extra = 0; readsLeft; extra++) {
    const winner = candidates.find(node => finishes(node, extra, false));
    if (winner) return winner.move;
  }
  return candidates[0].move;
}

// Called only on the automatic side's turn. Stop at the first decisive
// layer. If every layer ties, prefer a board play in row-major order.
export function chooseReply(path, read, afterMistake = false) {
  let moves = read(path);
  if (moves.length <= 1) return moves[0];
  if (afterMistake) return shortestReply(path, read, moves);
  for (const layer of replyLayers(path, read, moves)) {
    moves = layer.moves;
    if (moves.length === 1) break;
  }
  return moves.reduce((a, b) => moveOrder(a) <= moveOrder(b) ? a : b);
}
