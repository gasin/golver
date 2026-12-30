import assert from 'node:assert/strict';
import { test } from 'node:test';
import { calculateInitialValues } from './split-search.js';

const setup = JSON.stringify({size: 2, board: [{color:'B'}, null, null, null], targets:['aa']});
const ko = ['0','0','1','0','0'];
const limited = () => ({result:'Unknown', initial:null, search_work:{memory_limited:true}});

for (const turn of ['B', 'W']) {
  const win = turn === 'B' ? 'Alive' : 'Dead';
  for (const first of ['Dead', 'Ko', 'Alive']) {
    test(`incomplete split with ${turn} to play and one ${first} move`, async () => {
      const value = {result:first, ko:first === 'Ko' ? ko : null};
      const progress = [];
      const answer = await calculateInitialValues({setup, moves:[null]}, async req => {
        if (!req.solveMode) return limited();
        if (!req.calculate) return {turn, legal_moves: req.moves.length === 1 ? ['ba', null] : [null]};
        return req.moves[1] === 'ba' ? value : limited();
      }, Infinity, entry => progress.push(entry));
      assert.equal(answer.result, first === win ? win : 'Unknown');
      assert.equal(answer.initial, null);
      assert.deepEqual(answer.initial_progress, [['ba', value]]);
      assert.deepEqual(progress, answer.initial_progress);
      assert.equal(answer.search_work.memory_limited, true);
    });
  }
}

test('a shared proof survives an incomplete retry even without a known winning move', async () => {
  const result = await calculateInitialValues({setup}, async req => {
    if (!req.solveMode) return {...limited(), result:'Alive'};
    return req.calculate ? limited() : {turn:'B', legal_moves:[null]};
  }, Infinity);
  assert.equal(result.result, 'Alive');
  assert.equal(result.initial, null);
});
