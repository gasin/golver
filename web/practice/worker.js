import init, { preview_sgf, preview_continuation, set_memory_stop } from '../wasm/tsumego_wasm.js';
import { bestMoves, chooseReply, historyKey } from '../practice-reply.js';
import { compareValues, initialValueText } from '../initial-values.js';

const memory = new WebAssembly.Memory({ initial: 544, maximum: 4096 });
let setup, plan, initialKo, ready;

function position(moves, played) {
  const stored = plan?.book[historyKey(moves)];
  // Replay even a booked position to get captures, legal moves and loop events.
  // Outside the plan, solve only the actual position, with its full history.
  const state = stored && played ? played : JSON.parse(preview_continuation(
    setup, JSON.stringify(moves), stored ? undefined : 'initial-values'));
  const best = stored ?? bestMoves(state);
  const result = stored ? plan.value : state;
  if (stored && (best.some(m => !state.legal_moves.includes(m)) ||
      (!best.length !== !state.legal_moves.length) ||
      (state.result && initialValueText(state) !== initialValueText(result)))) {
    throw new Error('Inconsistent practice plan');
  }
  const value = result.result === 'Ko' ? ['Ko', ...result.ko] : [result.result];
  if (!moves.length) initialKo = result.result === 'Ko' ? {...result, turn: state.turn} : null;
  const betterKo = !best.length && result.result === 'Ko' && !!initialKo &&
    compareValues(initialKo, result) * (initialKo.turn === 'B' ? 1 : -1) > 0;
  return { best, turn: state.turn, board: state.board, value, legal: state.legal_moves, revisits: state.revisits, betterKo };
}

self.onmessage = async ({data}) => {
  try {
    ready ??= init({memory});
    await ready;
    set_memory_stop(Math.floor(4096 * 0.85));
    if (data.sgf) {
      const {board, size, targets, turn, move_points} = JSON.parse(preview_sgf(data.sgf, undefined, false));
      setup = JSON.stringify({board, size, targets, turn, move_points});
      plan = data.plan;
    }
    const {moves} = data;
    let played;
    if (moves.length) {
      played = JSON.parse(preview_continuation(setup, JSON.stringify(moves)));
      self.postMessage({played: played.board, revisits: played.revisits});
    }
    const current = position(moves, played);
    if (moves.length % 2 === 0 || !current.best.length) {
      self.postMessage({current});
      return;
    }
    const reply = chooseReply(current.best, data.afterMistake, move => {
      const state = JSON.parse(preview_continuation(setup, JSON.stringify([...moves, move])));
      return state.legal_moves.length === 0;
    });
    const next = position([...moves, reply]);
    if (String(next.value) !== String(current.value)) throw new Error('Reply changed the value');
    self.postMessage({current: next, reply, beforeReply: current});
  } catch (error) {
    self.postMessage({error: String(error)});
  }
};
