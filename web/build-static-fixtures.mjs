import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile, readdir, unlink, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { readDiagram, readLink, problemUrl } from './browser/problem.js';
import { solverError } from './browser/solver-messages.js';
import { editorSetup } from './browser/setup.js';
import { calculateInitialValues, initialValueText } from './browser/initial-values.js';

const [output, native] = process.argv.slice(2);
const wasm = await import(pathToFileURL(resolve(output, 'wasm/tsumego_wasm.js')));
await wasm.default({ module_or_path: await readFile(resolve(output, 'wasm/tsumego_wasm_bg.wasm')) });
const fixtures = JSON.parse(await readFile(new URL('../fixtures/tsumego-spec.json', import.meta.url), 'utf8'));
const examples = resolve(output, 'examples');
const existing = await readdir(examples);
const displayValue = v => Array.isArray(v) ? `Ko(${v.join(',')})` : v;
const index = [];
const published = new Set();
let continuations = 0;

// Exercise the same Wasm entry point used when switching from Edit to Analyze.
// A changed diagnostic must not silently fall back to a generic error.
for (const [diagram, ja, en] of [
  ['(;SZ[3]AB[aa]XQ[bb])', /対象石/, /target stone/],
  ['(;SZ[3]AB[aa]TR[aa])', /着手範囲/, /playing area/],
  ['(;SZ[3]AB[aa]AW[ba][ab]TR[aa]XQ[bb])', /呼吸点/, /liberties/],
  ['(;SZ[19]AB[aa]TR[aa]XQ[ss])', /128交点/, /128 intersections/],
]) {
  const setup = JSON.stringify(readDiagram(diagram));
  assert.throws(() => wasm.preview_continuation(setup, '[]'), error => {
    assert.match(solverError(error, 'ja'), ja);
    assert.match(solverError(error, 'en'), en);
    return true;
  }, diagram);
}

function verifyTrace(canonical, trace, label) {
  assert.ok(trace, label);
  let previous = canonical.board;
  let surviving = new Set(canonical.targets);
  const opposite = color => color === 'B' ? 'W' : 'B';
  for (const [ply, step] of trace.steps.entries()) {
    assert.equal(step.color, ply % 2 === 0 ? canonical.turn : opposite(canonical.turn), label);
    assert.equal(step.board.length, previous.length, label);
    if (step.point === null) assert.deepEqual(step.board.map(p => p?.color), previous.map(p => p?.color), label);
    else assert.ok(canonical.move_points.includes(step.point), label);
    assert.ok(step.targets.every(p => surviving.has(p)), label);
    surviving = new Set(step.targets);
    previous = step.board;
  }
  if (trace.reason === 'repetition') {
    const earlier = trace.first_seen_at;
    assert.ok(earlier >= 0 && earlier < trace.steps.length, label);
    const previousBoard = earlier === 0 ? canonical.board : trace.steps[earlier - 1].board;
    assert.deepEqual(previous.map(p => p?.color), previousBoard.map(p => p?.color), label);
  }
}

// Force both memory fallbacks without depending on the allocator or device.
// Only the interruption is simulated. Every fixed move is evaluated by Wasm.
async function verifySplit(setup, moves, expected) {
  const read = (prefix, mode) =>
    JSON.parse(wasm.preview_continuation(setup, JSON.stringify(prefix), mode));
  const limited = { search_work: { memory_limited: true } };
  for (const depth of [1, 2]) {
    const progress = [];
    let reads = 0;
    const result = await calculateInitialValues({ setup, moves }, async request => {
      if (!request.solveMode) return limited;
      if (!request.calculate) return read(request.moves);
      assert.equal(request.solveMode, 'value');
      if (request.moves.length < moves.length + depth && read(request.moves).legal_moves.length) {
        return limited;
      }
      reads++;
      return read(request.moves, 'value');
    }, Infinity, ([point, value]) => progress.push([point, initialValueText(value)]));
    assert.ok(reads > 0);
    assert.equal(initialValueText(result), initialValueText(expected));
    assert.deepEqual(result.initial, expected.initial);
    assert.deepEqual(progress.sort(), [...expected.initial].sort());
  }
}

for (const fixture of fixtures) {
  const { id, title, value, initial } = fixture;
  const expectedMoves = Object.fromEntries(Object.entries(initial).map(([m, v]) => [m, displayValue(v)]));
  // Fixed continuations are regressions only. Publishing their starting
  // diagrams with the values after replay would describe a different game.
  if (fixture.prefix) {
    const { board, turn, targets, move_points, prefix } = fixture;
    const setup = JSON.stringify({
      size: board.length, turn, targets, move_points,
      board: [...board.join('')].map(color => color === '.' ? null : { color, fixed: false }),
    });
    const replayed = JSON.parse(wasm.preview_continuation(setup, JSON.stringify(prefix), 'initial-values'));
    assert.equal(replayed.result, Array.isArray(value) ? 'Ko' : value, id);
    assert.deepEqual(replayed.ko, Array.isArray(value) ? value : null, id);
    assert.deepEqual(Object.fromEntries(replayed.initial), expectedMoves, id);
    continuations++;
    continue;
  }
  const sgf = fixture.sgf ?? await readFile(fixture.source, 'utf8');
  const canonical = JSON.parse(wasm.preview_sgf(sgf, undefined, false));
  const setup = JSON.stringify(editorSetup(canonical));
  const valueOnly = JSON.parse(wasm.preview_setup(setup, true));
  const valueLine = JSON.parse(wasm.preview_value_line(setup));
  const notifiedMoves = [];
  const initialValues = JSON.parse(wasm.preview_initial_values(setup, undefined, progress => {
    const [point, value] = JSON.parse(progress);
    notifiedMoves.push([point, initialValueText(value)]);
  }));
  assert.deepEqual(readDiagram(initialValues.sgf), editorSetup(canonical), id);
  assert.equal(notifiedMoves.length, Object.keys(expectedMoves).length, `${id} initial value notifications`);
  assert.deepEqual(Object.fromEntries(notifiedMoves), expectedMoves, `${id} initial value notifications`);
  if (id === 'ko-001') {
    await verifySplit(setup, [], initialValues);
    const prefix = [null, null, 'ba', 'ca'];
    const replayed = JSON.parse(wasm.preview_continuation(setup, JSON.stringify(prefix), 'initial-values'));
    await verifySplit(setup, prefix, replayed);
    const url = await problemUrl('https://example.org/solver/', { sgf: initialValues.sgf, moves: prefix });
    const link = await readLink(new URL(url).hash);
    const restored = JSON.parse(wasm.preview_continuation(
      JSON.stringify(link.setup), JSON.stringify(link.moves), 'initial-values'));
    for (const key of ['board', 'turn', 'legal_moves', 'revisits', 'initial', 'result', 'ko']) {
      assert.deepEqual(restored[key], replayed[key], key);
    }
  }
  const url = `./examples/${id}.sgf`;
  const path = resolve(output, url);
  await writeFile(path, initialValues.sgf + '\n');
  published.add(`${id}.sgf`);
  const lineFile = `${id}.value-line.solution.json`;
  const initialFile = `${id}.initial-values.solution.json`;
  for (const [verified, file, flag] of [
    [valueOnly, null, null],
    [valueLine, lineFile, '--show-value-line'],
    [initialValues, initialFile, '--show-initial-values'],
  ]) {
    const label = `${id} ${flag ?? 'value'}`;
    const { trace, search_work } = verified;
    const allMoves = flag === '--show-initial-values';
    const hasTrace = flag === '--show-value-line';
    assert.equal(verified.result, Array.isArray(value) ? 'Ko' : value, label);
    assert.deepEqual(verified.ko, Array.isArray(value) ? value : null, label);
    if (allMoves) assert.deepEqual(Object.fromEntries(verified.initial), expectedMoves, label);
    else assert.equal(verified.initial, null, label);
    if (hasTrace) {
      verifyTrace(canonical, trace, label);
      if (trace.steps.length) {
        assert.equal(expectedMoves[trace.steps[0].point ?? 'pass'], displayValue(value), label);
      }
    } else {
      assert.equal(trace, null, label);
    }
    if (native) {
      const result = execFileSync(native,
        ['solve', '--bundled-cnn', '--sgf', path, ...(flag ? [flag] : []), '--move-budget', String(search_work.limit)],
        { encoding: 'utf8' });
      if (flag) assert.ok(result.includes(`value=${displayValue(value)}\n`), label);
      else assert.equal(result.trim(), verified.result, label);
      assert.deepEqual(Object.fromEntries([...result.matchAll(/^move (\w+) (\S+)$/gm)].map(match => match.slice(1))),
        allMoves ? expectedMoves : {}, label);
      if (hasTrace) {
        const moves = trace.steps.map(step => (step.point ?? 'pass') + (step.paid_ko ? '*' : '')).join(' ');
        assert.ok(result.includes(`pv=[${moves}]\n`), `${label}: native and Wasm trace differ`);
        const list = trace.deactivations.map(d => `(${d.after}, ${d.resource === 'pass' ? 'Pass' : 'Ko'})`);
        if (list.length) assert.ok(result.includes(`deactivations=[${list.join(', ')}]\n`), label);
      } else {
        assert.doesNotMatch(result, /^(pv=|initial=Unknown$)/m, label);
      }
    }
    if (file) {
      await writeFile(resolve(examples, file), JSON.stringify(verified) + '\n');
      published.add(file);
    }
  }
  const { result, ko, search_work } = initialValues;
  const target = canonical.target;
  const [x, y] = [...target].map(c => c.charCodeAt(0) - 97);
  const entry = {
    title, url, turn: canonical.turn, target, target_color: canonical.board[y * canonical.size + x].color,
    result, ko, search_work,
    value_line: { url: `./examples/${lineFile}` },
    initial_values: { url: `./examples/${initialFile}` },
  };
  if (fixture.spec_example) entry.spec_example = fixture.spec_example;
  if (fixture.sample) entry.sample = true;
  index.push(entry);
}
for (const file of existing) {
  if ((file.endsWith('.sgf') || file.endsWith('.solution.json')) && !published.has(file)) {
    await unlink(resolve(examples, file));
  }
}
await writeFile(resolve(examples, 'index.json'), JSON.stringify(index, null, 2) + '\n');
console.log(`Verified all three modes for ${index.length} current-spec fixtures in Wasm${native ? ' and native CLI' : ''}`);
console.log(`Verified ${continuations} fixed continuations in Wasm`);
