// Audit a generated corner run without changing its selection or puzzle IDs.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import init, { spec_version, preview_sgf, preview_continuation } from '../dist-static/v3/wasm/tsumego_wasm.js';
import { blackChains } from './targets.mjs';
import { bestMoves } from '../browser/practice-reply.js';
import { initialValueText } from '../browser/initial-values.js';

const dir = process.argv[2];
if (!dir) throw new Error('Usage: node web/practice/check-targets.mjs CORNER_RUN');
await init({module_or_path: readFileSync(new URL('../dist-static/v3/wasm/tsumego_wasm_bg.wasm', import.meta.url))});

const run = JSON.parse(readFileSync(join(dir, 'run.json'), 'utf8'));
assert.equal(run.spec_version, spec_version(), 'Wrong rules version');

function audit({sgf, value, solution}, number) {
  const {board, size, turn, targets, move_points} = JSON.parse(preview_sgf(sgf, undefined, false));
  const [target] = targets;
  const first = solution[0];
  const representatives = blackChains(board, size, target);
  // Older runs contain only the original comparison target.
  if (targets.length > 1) assert.deepEqual(targets, representatives);
  function check(goals) {
    const input = JSON.stringify({board, size, turn, targets: goals, move_points});
    const state = JSON.parse(preview_continuation(input, '[]', 'initial-values'));
    const best = bestMoves(state).map(m => m ?? 'pass');
    const played = state.initial.find(([move]) => move === first)?.[1] ?? null;
    assert(played !== null || !state.legal_moves.length);
    return {goals, value: initialValueText(state), best, played: played && initialValueText(played)};
  }
  const separate = representatives.map(p => check([p]));
  const original = separate[representatives.indexOf(target)];
  assert.deepEqual(original.best, [first]);
  assert.equal(original.value, value);
  const joint = representatives.length === 1 ? original : check(representatives);
  const common = separate.every(row => row.best.includes(first));
  return {number, sgf, turn, target, first, value, common, separate, joint};
}

const rows = readFileSync(join(dir,'puzzles.jsonl'),'utf8').trim().split('\n');
for (const [i,line] of rows.entries()) {
  console.log(JSON.stringify(audit(JSON.parse(line), i+1)));
}
