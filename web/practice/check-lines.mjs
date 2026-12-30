// Replay the published puzzles through the actual worker, including moves
// beyond the reply table. Run after the static build with Node.js 22+.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { readDiagram } from '../browser/problem.js';
import { catalog } from './collection.mjs';

const site = new URL('../dist-static/', import.meta.url);
const read = url => readFileSync(url, 'utf8');

// Emulate only the worker boundary. Load Wasm from the build directory.
globalThis.fetch = url => new Response(readFileSync(url), {
  headers: {'Content-Type': 'application/wasm'},
});
let response;
globalThis.self = {postMessage(message) { response = message; }};
await import(new URL('v2/practice/worker.js', site));

async function send(data, id) {
  response = undefined;
  await self.onmessage({data});
  assert(response?.current, id + ' ' + (response?.error ?? 'missing worker result'));
  return response;
}

// A shared custom problem remains playable after the first target is taken.
// Undo and replay need the surviving markers at each step, not just at the root.
{
  const sgf = '(;SZ[9]PL[W]AB[aa][bc][cc][cd]AW[ba][ea:ee][ae:de]TR[aa][cc]XQ[aa:dd])';
  const moves = ['ab'];
  await self.onmessage({data: {sgf, setup: readDiagram(sgf), moves, restore: 'analysis'}});
  assert(response?.restored, response?.error);
  assert.deepEqual(response.restored.line.map(s => s.current.targets), [['aa','cc'], ['cc']]);
  const {current} = await send({moves, analysis: 1}, 'partial capture');
  assert.deepEqual(current.targets, ['cc']);
  assert(current.legal.length > 0);
  assert.equal(current.initial.length, current.legal.length);
}

for (const {id: collection} of catalog()) {
  const {plans} = JSON.parse(read(new URL('../../collections/'+collection+'/replies.json', import.meta.url)));
  const page = read(new URL('practice/'+collection+'/index.html', site));
  const puzzles = JSON.parse(page.match(/^const puzzles = (.*);$/m)[1]);
  assert.deepEqual(new Set(puzzles.map(p => p.id)), new Set(Object.keys(plans)));
  // The table contains optimal replies only. Switching to analysis must
  // evaluate every legal move without making an automatic reply.
  const first = puzzles[0];
  for (const spec_version of [undefined, '1.0.0']) {
    response = undefined;
    await self.onmessage({data: {sgf: first.sgf, plan: {...first.plan, spec_version}, moves: []}});
    assert.equal(response?.error, 'version');
    assert.equal(response.current, undefined);
  }
  const root = await send({sgf: first.sgf, plan: first.plan, moves: []}, first.id);
  assert.equal(root.current.initial, undefined);
  const move = root.current.best[0];
  const result = await send({moves: [move], analysis: 1}, first.id);
  assert.equal(result.analysis, 1);
  assert.equal(result.reply, undefined);
  assert.deepEqual(result.current.value, root.current.value);
  assert.equal(result.current.initial.length, result.current.legal.length);
  assert.equal(result.current.marks.size, result.current.legal.length);
  // Analysis links validate the line without requiring scores for prior
  // positions. The final position has no legal moves and a complete table.
  const moves = plans[first.id].shortest;
  await self.onmessage({data: {sgf: first.sgf, plan: first.plan, moves, restore: 'analysis'}});
  assert.equal(response.restored.line.length, moves.length + 1);
  assert(response.restored.line.every(state => state.current.initial === undefined));
  const end = await send({moves, analysis: 2}, first.id);
  assert.deepEqual(end.current.legal, []);
  assert.deepEqual(end.current.initial, []);
  assert.equal(end.current.incomplete, false);
  for (const {id, sgf, plan} of puzzles) {
    const line = plans[id].shortest;
    let {current} = await send({sgf, plan, moves: []}, id);
    const value = current.value;
    for (let i = 0; i < line.length; i += 2) {
      assert(current.best.includes(line[i]), id + ' at ply ' + (i+1));
      const next = await send({moves: line.slice(0, i+1)}, id);
      assert.equal(next.reply, line[i+1], id + ' after ply ' + (i+1));
      current = next.current;
      assert.deepEqual(current.value, value, id);
    }
    assert.equal(current.legal.length, 0, id);
  }
  console.log('Verified', puzzles.length, collection, 'solutions in the practice worker');
}
