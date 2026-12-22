import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bestMoves, chooseReply, useWinSearch } from '../browser/practice-reply.js';

const choose = tree => chooseReply([], path => tree[path.map(m => m ?? 'pass').join('/')] ?? []);

test('accept all exact ties including pass and compare all four ko components', () => {
  const state = {
    result: 'Ko', ko: ['0', '-1/2', '0', '1/4'],
    initial: [['cc', 'Ko(0,-1/2,0,1/4)'], ['dd', 'Ko(0,-1/2,0,-1/4)'], ['pass', 'Ko(0,-1/2,0,1/4)']],
  };
  assert.deepEqual(bestMoves(state), ['cc', null]);
  assert.throws(() => bestMoves({ ...state, initial: [['cc', 'Unknown']] }));
  assert.throws(() => bestMoves({ ...state, initial: [], legal_moves: [null] }));
});

test('only player width counts, even when the automatic side has many replies', () => {
  const tree = {
    '': ['aa','bb'], aa: ['x'], bb: ['x'],
    'aa/x': ['u'], 'bb/x': ['u','v','w'],
    'aa/x/u': ['x','y'], 'bb/x/u': ['x','y'], 'bb/x/v': ['x'],
  };
  assert.equal(choose(tree), 'bb');
  tree['bb/x/v'] = ['x','y'];
  assert.equal(choose(tree), 'aa');
});

test('compare all optimal player branches, independently of enumeration order', () => {
  const tree = {
    '': ['aa','bb'], aa: ['x','y'], bb: ['x','y'],
    'aa/x': ['u'], 'aa/y': ['u'], 'bb/x': ['u'], 'bb/y': ['u'],
    'aa/x/u': ['x','y'], 'aa/y/u': ['x','y'],
    'bb/x/u': ['x','y','z'], 'bb/y/u': ['x'],
  };
  // [1, 3] beats [2, 2]. No player move is picked or discarded.
  assert.equal(choose(tree), 'bb');
  tree.bb.reverse();
  assert.equal(choose(tree), 'bb');
  tree['bb/y/u'] = ['x','y'];
  assert.equal(choose(tree), 'aa');
});

test('prefer another decision over a terminal and stop at the first difference', () => {
  const tree = { '': ['aa', 'bb', 'cc'], aa: [], bb: ['x','y'], cc: ['x'] };
  assert.equal(chooseReply([], path => {
    assert.ok(path.length <= 1);
    return tree[path.map(m => m ?? 'pass').join('/')];
  }), 'cc');
  assert.equal(choose({ '': ['aa','bb'], aa: ['x'], bb: ['x'], 'bb/x': ['y'], 'bb/x/y': ['x','y'] }), 'bb');
});

test('pass can be essential. Terminal is distinct from pass', () => {
  assert.equal(choose({'': [null]}), null);
  assert.equal(choose({'': []}), undefined);
  assert.equal(choose({'': [null,'aa']}), 'aa');
  assert.equal(chooseReply([], p => p.length ? (p[0] ? ['x','y'] : ['x']) : [null,'aa']), null);
});

test('only after a mistake prefer immediate settlement, including a pass', () => {
  const read = path => path.length === 0 ? ['aa', null] : path[0] === null ? [] : ['bb'];
  assert.equal(chooseReply([], read, true), null);
  assert.equal(chooseReply([], read, false), 'aa');
  assert.equal(chooseReply([], () => [], true), undefined);
});

test('minimize the longest optimal player continuation, including later automatic choices', () => {
  const tree = {
    'cc': ['aa', 'bb'],
    'cc/aa': ['x', 'y'], // x ends at once, but y takes four plies in total
    'cc/aa/y': ['u'], 'cc/aa/y/u': ['x'],
    'cc/bb': ['x', 'y'],
    'cc/bb/x': ['u', 'v'], 'cc/bb/y': ['u', 'v'], // v ends on ply three
    'cc/bb/x/u': ['x'], 'cc/bb/y/u': ['x'],
  };
  const prefix = ['cc'];
  const seen = new Set();
  assert.equal(chooseReply(prefix, path => {
    const key = path.join('/');
    assert.ok(!seen.has(key));
    seen.add(key);
    return tree[key] ?? [];
  }, true), 'bb');
  assert.deepEqual(prefix, ['cc']);
  assert.equal(chooseReply([], path => path.length ? [] : [null, 'bb', 'aa'], true), 'aa');
});

test('an inconclusive length search falls back to a known optimal move', () => {
  let reads = 0;
  const reply = chooseReply([], () => {
    reads++;
    return [null, 'ab', 'ba'];
  }, true);
  assert.equal(reply, 'ba');
  assert.equal(reads, 129);
});

test('a changed reply can reverse the winner after a mistake', () => {
  // First corner problem after Black passes, White changes to bb and Black plays ba.
  const state = { turn: 'W', value: ['Alive'], best: ['ca', null] };
  assert.equal(useWinSearch(state, true), false);
  assert.equal(useWinSearch({ ...state, value: ['Dead'] }, true), true);
  assert.equal(useWinSearch({ ...state, turn: 'B' }, true), true);
  assert.equal(useWinSearch({ ...state, turn: 'B', value: ['Dead'] }, true), false);
  assert.equal(useWinSearch({ ...state, value: ['Ko'] }, true), false);
  assert.equal(useWinSearch({ ...state, turn: 'B' }, false), false);
});
