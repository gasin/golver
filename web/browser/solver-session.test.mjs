import { test } from 'node:test';
import assert from 'node:assert/strict';
import { hasCurrentValues, SolverWorker, VariationCache } from './solver-session.js';

const complete = { result: 'Ko', initial: [['pass', {result: 'Dead'}]], legal_moves: [null] };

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
    { result: 'Ko', initial: null, legal_moves: [null], initial_progress: [['pass', {result: 'Dead'}]] },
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

function mockWorker(t) {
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
}

test('reuse warmed workers independently and ignore errors from a retired worker', t => {
  mockWorker(t);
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

test('only current progress is accepted and abort leaves the board worker running', async t => {
  mockWorker(t);
  const board = new SolverWorker();
  const analysis = new SolverWorker();
  const foreground = board.get();
  const worker = analysis.get();
  const controller = new AbortController();
  const received = [];
  const pending = analysis.request({ calculate: true }, {
    signal: controller.signal, onProgress: entry => received.push(entry),
  });
  const {id} = worker.messages[0];
  const initialValue = ['bb', {result: 'Alive'}];
  const notify = id => worker.dispatchEvent(new MessageEvent('message', {data: {id, initialValue}}));
  notify(id + 1);
  notify(id);
  controller.abort();
  await assert.rejects(pending, {name: 'AbortError'});
  notify(id);
  assert.deepEqual(received, [initialValue]);
  assert(worker.terminated);
  assert.equal(board.get(), foreground);
  assert(!foreground.terminated);
  assert.notEqual(analysis.get(), worker);
});

test('successful requests clear the abort listener and a timeout retires the worker', async t => {
  mockWorker(t);
  const slot = new SolverWorker();
  const worker = slot.get();
  const controller = new AbortController();
  const pending = slot.request({}, {signal: controller.signal});
  const data = {id: worker.messages[0].id, reusable: true, preview: complete};
  worker.dispatchEvent(new MessageEvent('message', {data}));
  assert.deepEqual(await pending, data);
  controller.abort();
  assert.equal(slot.get(), worker);
  await assert.rejects(slot.request({}, {timeLimit: 0}), {name:'TimeoutError'});
  assert(worker.terminated);
});

test('retiring a worker settles pending requests without waiting for the timeout', async t => {
  mockWorker(t);
  const slot = new SolverWorker();
  const worker = slot.get();
  const first = slot.request({}, {timeLimit: 100});
  const second = slot.request({}, {timeLimit: 100});
  worker.dispatchEvent(new MessageEvent('message', {data: {id: worker.messages[0].id, reusable: false}}));
  await Promise.all([first, assert.rejects(second, {name: 'AbortError'})]);
  const replacement = slot.get();
  const pending = slot.request({}, {timeLimit: 100});
  worker.dispatchEvent(new Event('error'));
  assert.equal(slot.get(), replacement);
  replacement.dispatchEvent(new Event('error'));
  await assert.rejects(pending, /worker failed/);
});

test('require structured initial values and two exact fractions before reusing a result', () => {
  const ko = {result:'Ko', ko:['1/2','-1/2']};
  const old = {...ko, ko:['1/2','-1/2','2','0','-1/4']};
  const solved = {...ko, initial:[['aa', ko], ['pass', {result:'Dead', ko:null}]]};
  const valid = value => hasCurrentValues({spec_version:'3', ...value}, '3');
  assert(!valid({result:'Alive', initial:[], spec_version:undefined}));
  assert(!valid({result:'Dead', initial:[], spec_version:'2'}));
  assert(valid(solved));
  assert(valid({result:'Alive', initial:[]}));
  assert(!valid({...solved, ...old}));
  for (const value of ['Dead', old, {result:'Unknown'}, {...ko, ko:['1/0','0']}]) {
    assert(!valid({...solved, initial:[['aa', value]]}));
  }
  for (const x of ['-0', '01', '2/4', '0/2', '-3/1', '1/-2', 0]) {
    assert(!valid({...solved, ko:[x, '0']}));
  }
  assert(!valid({...solved, initial:null}));
});
