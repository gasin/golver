import { test } from 'node:test';
import assert from 'node:assert/strict';
import { SolverWorker, VariationCache } from './solver-session.js';

const complete = { result: 'Ko', initial: [['pass', 'Dead']], legal_moves: [null] };

test('cache keys include the starting setup and ordered history with passes', () => {
  const cache = new VariationCache();
  const moves = ['ba', null, 'aa'];
  cache.save('setup', moves, complete);
  assert.equal(cache.get('other', moves), undefined);
  assert.equal(cache.get('setup', ['ba', 'aa']), undefined);
  assert.equal(cache.get('setup', [null, 'ba', 'aa']), undefined);
  const hit = cache.get('setup', [...moves]);
  hit.initial.pop();
  assert.equal(cache.get('setup', moves).initial.length, 1);
  cache.clear();
  assert.equal(cache.get('setup', moves), undefined);
});

test('reuse terminal rulings but never a partial evaluation or failed search', () => {
  const cache = new VariationCache();
  for (const preview of [
    { legal_moves: [null] },
    { ...complete, result: 'Unknown' },
    { ...complete, search_work: { memory_limited: true } },
    { result: 'Ko', initial: null, legal_moves: [null], initial_progress: [['pass', 'Dead']] },
  ]) {
    cache.save('setup', [null], preview);
    assert.equal(cache.get('setup', [null]), undefined);
  }
  const terminal = { result: 'Ko', legal_moves: [], revisits: [{ ruling: { kind: 'finite' } }] };
  cache.save('setup', [null, null], terminal);
  assert.deepEqual(cache.get('setup', [null, null]), terminal);
});

test('evict the least recently visited variation', () => {
  const cache = new VariationCache();
  for (let i = 0; i < 64; i++) cache.save(String(i), ['ba'], complete);
  cache.get('0', ['ba']);
  cache.save('64', ['ba'], complete);
  assert.deepEqual(cache.get('0', ['ba']), complete);
  assert.equal(cache.get('1', ['ba']), undefined);
});

test('reuse warmed workers independently and ignore errors from a retired worker', t => {
  const previous = globalThis.Worker;
  t.after(() => {
    if (previous === undefined) delete globalThis.Worker;
    else globalThis.Worker = previous;
  });
  globalThis.Worker = class extends EventTarget {
    messages = [];
    terminated = false;
    postMessage(data) { this.messages.push(data); }
    terminate() { this.terminated = true; }
  };
  const board = new SolverWorker();
  const analysis = new SolverWorker();
  board.warm(256);
  analysis.warm(256);
  const a = analysis.get();
  const b = board.get();
  analysis.warm(256);
  assert.deepEqual(a.messages, [{ warmup: true, memoryLimit: 256 }]);
  assert.equal(analysis.get(), a);
  analysis.discard();
  assert.ok(a.terminated);
  analysis.warm(128);
  const replacement = analysis.get();
  assert.equal(replacement.messages[0].memoryLimit, 128);
  a.dispatchEvent(new Event('error'));
  assert.equal(analysis.get(), replacement);
  replacement.dispatchEvent(new Event('error'));
  assert.ok(replacement.terminated);
  assert.notEqual(analysis.get(), replacement);
  assert.equal(board.get(), b);
  assert.ok(!b.terminated);
});
