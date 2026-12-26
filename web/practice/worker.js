import init, { preview_sgf, preview_continuation, set_memory_stop } from '../wasm/tsumego_wasm.js';
import { bestMoves, chooseReply, historyKey } from '../practice-reply.js';
import { replayLine } from './analysis.js';
import { moveEvaluation } from '../move-evaluation.js';
import { compareValues, initialValueText } from '../initial-values.js';

const memory = new WebAssembly.Memory({ initial: 544, maximum: 4096 });
let setup, plan, initialKo, defender, ready;

function replay(moves, mode) {
  return JSON.parse(preview_continuation(setup, JSON.stringify(moves), mode));
}

function position(moves, played, analyze = false) {
  // Practice uses the published reply order. Analysis needs the value of
  // every legal move, including moves outside the reply table.
  const stored = analyze ? undefined : plan?.book[historyKey(moves)];
  const state = stored ? played ?? replay(moves) : replay(moves, 'initial-values');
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
    compareValues(initialKo, result) * (initialKo.turn === defender ? 1 : -1) > 0;
  const current = { best, turn: state.turn, board: state.board, value, legal: state.legal_moves, revisits: state.revisits, betterKo };
  if (!stored) {
    current.initial = state.initial;
    current.marks = new Map(state.initial.map(([point, score]) =>
      [point, moveEvaluation(state, score, state.turn === defender)]));
  }
  return current;
}

function respond(moves, current, afterMistake) {
  const reply = chooseReply(current.best, afterMistake, move =>
    replay([...moves, move]).legal_moves.length === 0);
  const next = position([...moves, reply]);
  if (String(next.value) !== String(current.value)) throw new Error('Reply changed the value');
  return {current: next, reply};
}

self.onmessage = async ({data}) => {
  try {
    ready ??= init({memory});
    await ready;
    set_memory_stop(Math.floor(4096 * 0.85));
    if (data.sgf) {
      const {board, size, targets, turn, move_points} = data.setup ?? JSON.parse(preview_sgf(data.sgf, undefined, false));
      const [x,y] = [...targets[0]].map(c => c.charCodeAt(0)-97);
      defender = board[y*size+x].color;
      setup = JSON.stringify({board, size, targets, turn, move_points});
      plan = data.plan;
    }
    const {moves, analysis} = data;
    if (data.restore) {
      if (moves.length) replay(moves);
      const restored = replayLine(moves, data.restore === 'analysis', path => position(path), respond);
      self.postMessage({restored});
      return;
    }
    let played;
    if (moves.length) {
      played = replay(moves);
      self.postMessage({played: played.board, revisits: played.revisits, analysis});
    }
    const current = position(moves, played, !!analysis);
    if (analysis || moves.length % 2 === 0 || !current.best.length) {
      self.postMessage({current, analysis});
      return;
    }
    self.postMessage({...respond(moves, current, data.afterMistake), beforeReply: current});
  } catch (error) {
    self.postMessage({error: String(error), analysis: data.analysis});
  }
};
