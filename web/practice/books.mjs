// Keep expensive optimal-move searches out of the static site build.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { initialValueText } from '../browser/initial-values.js';
import { bestMoves, historyKey } from '../browser/practice-reply.js';

const planner = ['./plan.mjs', '../browser/practice-reply.js', '../browser/initial-values.js']
  .map(file => readFileSync(new URL(file, import.meta.url), 'utf8').replaceAll('\r\n','\n'));

// Bind the table to its inputs and ranking policy. Reordering a collection is safe.
function fingerprint(puzzles, plans, specVersion) {
  const rows = puzzles.map(({id, sgf}) => [id, sgf, plans[id]]);
  rows.sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
  return createHash('sha256').update(JSON.stringify([specVersion, planner, rows])).digest('hex');
}

export function serializeBooks(positions, specVersion) {
  assert(typeof specVersion === 'string' && specVersion.length);
  const plans = Object.fromEntries(positions.map(({id, plan}) => [id, plan]));
  const rows = Object.entries(plans).map(([id, plan]) => JSON.stringify(id)+':'+JSON.stringify(plan));
  return '{"spec_version":'+JSON.stringify(specVersion)+',"digest":"'+fingerprint(positions,plans,specVersion)+'","plans":{\n'+rows.join(',\n')+'\n}}\n';
}

export function loadBooks(puzzles, {spec_version, digest, plans}, id, specVersion) {
  assert(specVersion && spec_version === specVersion,
    'Wrong rules version. Run node web/practice/build.mjs --plans '+id);
  assert.equal(Object.keys(plans).length, puzzles.length, id);
  assert.equal(digest, fingerprint(puzzles,plans,specVersion),
    'Stale replies. Run node web/practice/build.mjs --plans '+id);
  return plans;
}

// Replay every stored prefix. A forced player move and the selected automatic
// reply must lead to the next entry. Expand all choices at the first branch.
export function checkBook({id, first, value}, plan, replay, minForced, verifyMoves = false) {
  assert.equal(initialValueText(plan.value), value, id);
  assert.deepEqual(plan.book[''], [first], id);
  let visited = 0;
  function visit(path, branched) {
    const key = historyKey(path);
    const best = plan.book[key];
    assert(Array.isArray(best), id+' missing '+key);
    visited++;
    const solve = verifyMoves && best.length > 0;
    const state = replay(path, solve ? 'initial-values' : undefined);
    if (solve) {
      // The first stored reply is ranked. Grading depends on the whole set, including ties.
      const label = id + ' at ' + (key || 'root');
      assert.equal(initialValueText(state), value, label);
      assert.deepEqual(new Set(bestMoves(state)), new Set(best), label);
    }
    assert.equal(new Set(best).size, best.length, id);
    assert(best.every(move => state.legal_moves.includes(move)), id+' illegal move at '+key);
    const playerTurn = path.length % 2 === 0;
    if (path.length < 2 * minForced - 1) {
      assert(best.length, id+' ended before the required player decisions');
      if (playerTurn) assert.equal(best.length, 1, id+' early choice at '+key);
    }
    if (!best.length) {
      assert.equal(state.legal_moves.length, 0, id);
      assert.equal(initialValueText(state), value, id);
      return;
    }
    if (!playerTurn || best.length === 1) {
      visit([...path, best[0]], branched);
    } else if (!branched) {
      for (const move of best) visit([...path, move], true);
    }
  }
  visit([], false);
  assert.equal(visited, Object.keys(plan.book).length, id+' unreachable entries');

  const line = plan.shortest;
  for (let i = 0; i < line.length; i++) {
    const best = plan.book[historyKey(line.slice(0, i))];
    if (!best) break;
    assert(i % 2 ? line[i] === best[0] : best.includes(line[i]), id+' wrong line');
  }
  const end = replay(line);
  assert.equal(end.legal_moves.length, 0, id+' incomplete line');
  assert.equal(initialValueText(end), value, id);
}
