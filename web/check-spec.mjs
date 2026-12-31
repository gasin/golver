// Run after build-browser.sh with a local checkout of the specification.
// Compare the benchmark SGFs with the specification, including its canonical CHOSEI-001.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import * as wasm from './dist-static/v3/wasm/tsumego_wasm.js';
import { editorSetup, sgfPoint } from './browser/setup.js';
import { initialValueText } from './browser/initial-values.js';

const [spec, cli = 'target/release/tsumego_cli'] = process.argv.slice(2);
if (!spec) throw new Error('Usage: node web/check-spec.mjs PATH_TO_TSUMEGO_SPEC [CLI]');
const json = path => JSON.parse(readFileSync(path, 'utf8'));
const { current: published } = json(resolve(spec, 'versions.json'));
const suite = json('fixtures/benchmarks/spec-v3.json');
const revision = execFileSync('git', ['-C', spec, 'rev-parse', 'HEAD'], { encoding: 'utf8' }).trim();
assert.equal(revision, suite.spec_revision, 'Check out the pinned tsumego-spec revision');
// The pinned upstream release still defines v2. Use its board inputs with
// the independently computed draft expectations until v3 is published.
const draft = suite.spec_version === '3.0.0-draft.1';
if (draft) assert.equal(published.version, '2.0.0', 'Unexpected draft board source');
const current = draft ? {version: suite.spec_version, ko_fields: suite.ko_fields} : published;
assert.equal(current.version, suite.spec_version);
await wasm.default({ module_or_path: readFileSync('web/dist-static/v3/wasm/tsumego_wasm_bg.wasm') });
assert.equal(wasm.spec_version(), current.version);
assert.equal(execFileSync(cli, ['--version'], { encoding: 'utf8' }).trim(),
  `tsumego_cli ${wasm.golver_version()} (tsumego-spec ${current.version})`);
assert.deepEqual(current.ko_fields, ['effective_pass', 'mu_k']);

const render = v => Array.isArray(v) ? `Ko(${v.join(',')})` : v;
const fixtures = draft ? json('fixtures/benchmarks/draft14.json') : json(resolve(spec, current.fixtures));
const referenceIds = Object.keys(suite.cases).filter(id => !id.startsWith('6x6_'));
assert.deepEqual(Object.keys(fixtures).sort(), referenceIds.map(id => id.toUpperCase()).sort());
let moves = 0;
for (const [id, expected] of Object.entries(fixtures)) {
  const path = suite.cases[id.toLowerCase()];
  const diagram = json(resolve(spec, 'fixtures/board', id + '.json'));
  const position = JSON.parse(wasm.preview_sgf(readFileSync(path, 'utf8'), undefined, false));
  const setup = editorSetup(position);
  assert.equal(setup.size, diagram.size, id);
  assert.equal(setup.turn, diagram.turn === 'white' ? 'W' : 'B', id);
  assert.deepEqual([...setup.targets].sort(), [...diagram.targets].sort(), id);
  const area = diagram.q === 'all'
    ? Array.from({ length: setup.size ** 2 }, (_, i) => sgfPoint(i, setup.size))
    : [...diagram.q];
  assert.deepEqual(setup.move_points, area.sort(), id);
  const points = color => setup.board.flatMap((s, i) => s?.color === color
    ? [sgfPoint(i, setup.size)] : []);
  assert.deepEqual(points('B').sort(), [...diagram.black].sort(), id);
  assert.deepEqual(points('W').sort(), [...diagram.white].sort(), id);

  const defenders = diagram.defender === 'white' ? diagram.white : diagram.black;
  assert.ok(setup.targets.every(point => defenders.includes(point)), id);

  const input = JSON.stringify(setup);
  const result = JSON.parse(wasm.preview_initial_values(input));
  const first = Object.entries(expected.moves).map(([m, v]) => [m, render(v)]);
  assert.equal(initialValueText(result), render(expected.value), id);
  assert.deepEqual(Object.fromEntries(result.initial.map(([m,v]) => [m, initialValueText(v)])), Object.fromEntries(first), id);
  const optimal = result.initial.filter(([, value]) => initialValueText(value) === initialValueText(result));
  assert.deepEqual(optimal.map(([move]) => move).sort(), [...expected.optimal_moves].sort(), id);
  const native = execFileSync(cli, ['solve', '--sgf', path, '--bundled-cnn', '--show-initial-values'],
    { encoding: 'utf8' }).trim().split(/\r?\n/);
  assert.deepEqual(native.sort(), ['value=' + render(expected.value),
    ...first.map(([m, v]) => `move ${m} ${v}`)].sort(), id);

  // Optimal play may have ties. Replay the reference line instead of requiring
  // identical move ordering or the same representative line from both solvers.
  const line = expected.line.map(m => m === 'pass' ? null : m);
  for (let i = 0; i < line.length; i++) {
    const state = i === 0 ? result : JSON.parse(wasm.preview_continuation(
      input, JSON.stringify(line.slice(0, i)), 'initial-values'));
    assert.equal(initialValueText(state), render(expected.value), id);
    const choice = state.initial.find(([move]) => move === expected.line[i]);
    assert(choice, id + ' illegal reference move at ply ' + (i + 1));
    assert.equal(initialValueText(choice[1]), render(expected.value), id);
  }
  const end = JSON.parse(wasm.preview_continuation(input, JSON.stringify(line)));
  assert.deepEqual(end.legal_moves, [], id);
  assert.equal(initialValueText(end), render(expected.value), id);
  const lap = end.revisits?.at(-1);
  // The specification groups ordinary lap outcomes under repetition.
  const ordinary = ['balanced_ko', 'pass_balance', 'ko_balance', 'no_pass_or_threat'];
  const reason = ordinary.includes(lap?.reason) ? 'repetition' : lap?.reason ?? 'board';
  assert.equal(reason, expected.reason, id);
  assert.equal(lap?.first_seen_at ?? null, expected.first_seen_at ?? null, id);
  assert.deepEqual(lap?.ruling ?? null, expected.ruling ?? null, id);
  moves += first.length;
}
console.log(`Golver ${wasm.golver_version()} / tsumego-spec ${current.version} / board source @ ${revision}`);
console.log(`Verified ${Object.keys(fixtures).length} roots and reference lines, ${moves} first moves`);
