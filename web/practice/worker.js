import init, { practice_win, preview_sgf, preview_continuation, set_memory_stop } from '../wasm/tsumego_wasm.js';
import { bestMoves, chooseReply } from '../practice-reply.js';
import { compareValues } from '../initial-values.js';

const memory = new WebAssembly.Memory({ initial: 544, maximum: 4096 });

let initialKo;
function position(setup, moves) {
  const state = JSON.parse(preview_continuation(setup, JSON.stringify(moves), 'initial-values'));
  const best = bestMoves(state);
  const value = state.result === 'Ko' ? [state.result, ...state.ko] : [state.result];
  // A hand-picked reply can improve the player's result again after a mistake.
  if (!moves.length) initialKo = state.result === 'Ko' ? state : null;
  const betterKo = !best.length && state.result === 'Ko' && !!initialKo &&
    compareValues(initialKo, state) * (initialKo.turn === 'B' ? 1 : -1) > 0;
  return { best, board: state.board, value, legal: state.legal_moves, revisits: state.revisits, betterKo };
}

let setup;
let ready;
self.onmessage = async ({data}) => {
  try {
    ready ??= init({memory});
    await ready;
    set_memory_stop(Math.floor(4096 * 0.85));
    if (data.sgf) {
      const {board, size, targets, turn, move_points} = JSON.parse(preview_sgf(data.sgf, undefined, false));
      setup = JSON.stringify({board, size, targets, turn, move_points});
    }
    const {moves} = data;
    if (moves.length) {
      // Show captures before the more expensive evaluation of every reply.
      const {board, revisits} = JSON.parse(preview_continuation(setup, JSON.stringify(moves)));
      self.postMessage({played: board, revisits});
    }
    const current = position(setup, moves);
    // Even-length paths include the initial position and user-specified replies.
    if (moves.length % 2 === 0 || !current.best.length) {
      self.postMessage({current});
      return;
    }
    // Calculate a single reply. The next decision starts with the user's actual move.
    // Keep only the immediate children for this decision. Deeper branches
    // are visited once and need no cache.
    const children = new Map();
    const read = path => {
      if (path === moves) return current.best;
      const child = position(setup, path);
      if (path.length === moves.length + 1) children.set(path.at(-1), child);
      return child.best;
    };
    let reply;
    if (data.afterMistake && current.best.length > 1 && current.value[0] !== 'Ko') {
      // After a mistake the automatic side has a forced win or a ko.
      // With a forced win, test all player moves directly in Rust.
      const win = JSON.parse(practice_win(setup, JSON.stringify(moves),
        JSON.stringify(current.best), 100_000));
      // Limit only the length tie-break. Pass (null) is a valid winner.
      reply = win === null ? current.best[0] : win[0];
    } else {
      reply = chooseReply(moves, read, data.afterMistake);
    }
    if (!current.best.includes(reply)) throw new Error('Invalid reply');
    const next = children.get(reply) ?? position(setup, [...moves, reply]);
    if (String(next.value) !== String(current.value)) throw new Error('Reply changed the value');
    self.postMessage({current: next, reply, beforeReply: current});
  } catch (error) {
    self.postMessage({error: String(error)});
  }
};
