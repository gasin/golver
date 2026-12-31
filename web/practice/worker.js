import init, { spec_version, preview_sgf, preview_continuation, set_memory_stop } from '../wasm/tsumego_wasm.js';
import { chooseReply, historyKey } from '../practice-reply.js';
import { replayLine } from './analysis.js';
import { evaluatedMoves } from '../practice-evaluation.js';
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
  // Trial replay already computes the exact ruling at a terminal. There
  // are no moves left to grade and no need to repeat the auxiliary search.
  const state = stored ? played ?? replay(moves)
    : played?.legal_moves.length === 0 ? {...played, initial: []}
    : replay(moves, 'initial-values');
  const movesInfo = stored ? {best: stored} : evaluatedMoves(state, defender, analyze);
  const result = stored ? plan.value : state;
  if (stored && (stored.some(m => !state.legal_moves.includes(m)) ||
      (!stored.length !== !state.legal_moves.length) ||
      (state.result && initialValueText(state) !== initialValueText(result)))) {
    throw new Error('Inconsistent practice plan');
  }
  const value = result.result === 'Ko' ? ['Ko', ...result.ko] : [result.result];
  if (!analyze && !moves.length) initialKo = result.result === 'Ko' ? {...result, turn: state.turn} : null;
  const betterKo = !state.legal_moves.length && result.result === 'Ko' && !!initialKo &&
    compareValues(initialKo, result) * (initialKo.turn === defender ? 1 : -1) > 0;
  return { ...movesInfo, turn: state.turn, board: state.board, targets: state.targets, value, legal: state.legal_moves, revisits: state.revisits, betterKo };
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
      if (data.specVersion !== spec_version() ||
          (data.plan && data.plan.spec_version !== spec_version())) {
        setup = plan = initialKo = undefined;
        self.postMessage({error: 'version', analysis: data.analysis});
        return;
      }
      if (data.plan) initialValueText(data.plan.value);
      const {board, size, targets, turn, move_points} = data.setup ?? JSON.parse(preview_sgf(data.sgf, undefined, false));
      const [x,y] = [...targets[0]].map(c => c.charCodeAt(0)-97);
      defender = board[y*size+x].color;
      setup = JSON.stringify({board, size, targets, turn, move_points});
      plan = data.plan;
      // A fresh worker may resume practice after an interrupted analysis.
      initialKo = data.initialValue?.[0] === 'Ko'
        ? {result: 'Ko', ko: data.initialValue.slice(1), turn} : null;
    }
    const {moves, analysis} = data;
    if (data.restore) {
      if (moves.length) replay(moves);
      // A shared analysis has no grades. Replay its history without solving
      // each prefix, then let the UI request the displayed position.
      const analyze = data.restore === 'analysis';
      const read = analyze ? path => {
        const {board, targets, legal_moves, revisits} = replay(path);
        return {board, targets, legal: legal_moves, revisits};
      } : path => position(path);
      const restored = replayLine(moves, analyze, read, respond);
      self.postMessage({restored, restore: data.restore});
      return;
    }
    let played;
    if (moves.length) {
      played = replay(moves);
      self.postMessage({played: played.board, targets: played.targets, analysis});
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
