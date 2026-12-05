import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile, readdir, unlink, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { editorSetup } from './static-preview/setup.js';

const [output, native] = process.argv.slice(2);
const wasm = await import(pathToFileURL(resolve(output, 'wasm/tsumego_wasm.js')));
await wasm.default({ module_or_path: await readFile(resolve(output, 'wasm/tsumego_wasm_bg.wasm')) });
const fixtures = JSON.parse(await readFile(new URL('../fixtures/tsumego-spec.json', import.meta.url), 'utf8'));
const examples = resolve(output, 'examples');
const existing = await readdir(examples);
const budget = 10_000_000;
const displayValue = v => Array.isArray(v) ? `Ko(${v.join(',')})` : v;
const index = [];
const published = new Set();

for (const fixture of fixtures) {
  const { id, title, value, initial } = fixture;
  const sgf = fixture.sgf ?? await readFile(fixture.source, 'utf8');
  const canonical = JSON.parse(wasm.preview_sgf(sgf, undefined, false));
  const setup = JSON.stringify(editorSetup(canonical));
  const verified = JSON.parse(wasm.preview_setup(setup, true, budget));
  assert.equal(verified.result, Array.isArray(value) ? 'Ko' : value, id);
  assert.deepEqual(verified.ko, Array.isArray(value) ? value : null, id);
  const expectedMoves = Object.fromEntries(Object.entries(initial).map(([m, v]) => [m, displayValue(v)]));
  assert.deepEqual(Object.fromEntries(verified.initial), expectedMoves, id);
  const { trace } = verified;
  let previous = canonical.board;
  let surviving = new Set(canonical.targets);
  const opposite = color => color === 'B' ? 'W' : 'B';
  for (const [ply, step] of trace.steps.entries()) {
    assert.equal(step.color, ply % 2 === 0 ? canonical.turn : opposite(canonical.turn), id);
    assert.equal(step.board.length, previous.length, id);
    if (step.point === null) assert.deepEqual(step.board.map(p => p?.color), previous.map(p => p?.color), id);
    else assert.ok(canonical.move_points.includes(step.point), id);
    assert.ok(step.targets.every(p => surviving.has(p)), id);
    surviving = new Set(step.targets);
    previous = step.board;
  }
  if (trace.reason === 'repetition') {
    const earlier = trace.first_seen_at;
    assert.ok(earlier >= 0 && earlier < trace.steps.length, id);
    const previousBoard = earlier === 0 ? canonical.board : trace.steps[earlier - 1].board;
    assert.deepEqual(previous.map(p => p?.color), previousBoard.map(p => p?.color), id);
  }
  const url = `./examples/${id}.sgf`;
  const path = resolve(output, url);
  await writeFile(path, verified.sgf + '\n');
  published.add(`${id}.sgf`);
  if (native) {
    const result = execFileSync(native, ['solve', '--sgf', path, '--show-trace', '--move-budget', String(budget)], { encoding: 'utf8' });
    assert.ok(result.includes(`value=${displayValue(value)}\n`), id);
    assert.deepEqual(Object.fromEntries([...result.matchAll(/^move (\w+) (\S+)$/gm)].map(match => match.slice(1))), expectedMoves, id);
    const moves = trace.steps.map(step => (step.point ?? 'pass') + (step.paid_ko ? '*' : '')).join(' ');
    assert.ok(result.includes(`pv=[${moves}]\n`), `${id}: native and Wasm trace differ`);
    const list = trace.deactivations.map(d => `(${d.after}, ${d.resource === 'pass' ? 'Pass' : 'Ko'})`);
    if (list.length) assert.ok(result.includes(`deactivations=[${list.join(', ')}]\n`), id);
  }
  // Preserve the browser's work limit when displaying precomputed results.
  const live = verified.search_work.evaluations > 1_000_000 ?
    JSON.parse(wasm.preview_setup(setup, true)) : verified;
  const { result, ko, search_work } = live;
  const target = canonical.target;
  const [x, y] = [...target].map(c => c.charCodeAt(0) - 97);
  const entry = { title, url, turn: canonical.turn, target, target_color: canonical.board[y * canonical.size + x].color,
    result, ko, search_work: { ...search_work, limit: 1_000_000 } };
  if (fixture.spec_example) entry.spec_example = fixture.spec_example;
  if (result === 'Unknown') {
    const file = `${id}.solution.json`;
    entry.solution = { url: `./examples/${file}`, result: verified.result, ko: verified.ko };
    await writeFile(resolve(examples, file), JSON.stringify(verified) + '\n');
    published.add(file);
  }
  index.push(entry);
}
for (const file of existing) {
  if ((file.endsWith('.sgf') || file.endsWith('.solution.json')) && !published.has(file)) {
    await unlink(resolve(examples, file));
  }
}
await writeFile(resolve(examples, 'index.json'), JSON.stringify(index, null, 2) + '\n');
console.log(`Verified ${index.length} current-spec fixtures in Wasm${native ? ' and native CLI' : ''}`);
