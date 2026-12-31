import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile, readdir, unlink, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { readDiagram, readLink, problemUrl } from './browser/problem.js';
import { solverError } from './browser/solver-messages.js';
import { editorSetup } from './browser/setup.js';
import { calculateInitialValues } from './browser/split-search.js';
import { initialValueText } from './browser/initial-values.js';

const [output, native] = process.argv.slice(2);
const wasm = await import(pathToFileURL(resolve(output, 'wasm/tsumego_wasm.js')));
await wasm.default({ module_or_path: await readFile(resolve(output, 'wasm/tsumego_wasm_bg.wasm')) });
const golverVersion = wasm.golver_version();
const specVersion = wasm.spec_version();
const manifest = JSON.parse(await readFile(new URL('../fixtures/benchmarks/spec-v3.json', import.meta.url), 'utf8'));
assert.equal(specVersion, manifest.spec_version, 'The build and reference suite use different rules');
if (native) {
  const cli = execFileSync(native, ['--version'], { encoding: 'utf8' }).trim();
  assert.equal(cli, `tsumego_cli ${golverVersion} (tsumego-spec ${specVersion})`, 'Native and Wasm releases differ');
}
const fixtures = JSON.parse(await readFile(new URL('../fixtures/tsumego-spec.json', import.meta.url), 'utf8'));
const examples = resolve(output, 'examples');
const existing = await readdir(examples);
const displayValue = v => Array.isArray(v) ? `Ko(${v.join(',')})` : v;
const index = [];
const published = new Set();
let continuations = 0;

// Completed diagrams must agree across the editor and the direct SGF loader.
{
  const root = '(;SZ[4]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab])';
  const direct = sgf => JSON.parse(wasm.preview_sgf(sgf, undefined, true));
  const editor = sgf => JSON.parse(wasm.preview_initial_values(JSON.stringify(readDiagram(sgf))));
  for (const sgf of [root, root.replace('[ba]', '[ba:ca]').replace('[ab]', '[ab:bc]')]) {
    const a = direct(sgf), b = editor(sgf);
    assert.deepEqual(a.board, b.board);
    assert.equal(a.turn, b.turn);
    assert.deepEqual(a.targets, b.targets);
    assert.deepEqual(new Set(a.move_points), new Set(b.move_points));
    assert.equal(initialValueText(a), initialValueText(b));
  }
  for (const sgf of [root.slice(0,-1), root.replace('ba','baca'),
    ...['PL[W]', 'GM[2]', 'MA[bb]', 'SZ[4]'].map(prop => root.replace('XQ', prop+'XQ'))]) {
    assert.throws(() => direct(sgf), sgf);
    assert.throws(() => editor(sgf), sgf);
  }
}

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

function textEntries(entries) {
  return entries.map(([move, value]) => [move, initialValueText(value)]);
}

// Older editor payloads omit targets. An explicit list must always take precedence.
{
  const {targets, ...legacy} = readDiagram('(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab])');
  legacy.target = targets[0];
  const read = setup => JSON.parse(wasm.preview_setup(JSON.stringify(setup), false));
  assert.deepEqual(read(legacy).targets, targets);
  assert.deepEqual(read({...legacy, targets:['ba']}).targets, ['ba']);
  assert.throws(() => read({...legacy, targets:[]}), /対象の石/);
}

// Captured targets must disappear even when the first representative is lost.
{
  const setup = readDiagram('(;SZ[9]PL[W]AB[ab][ac][ba]AW[bb][ca][ae:ee][ea:ed]TR[ba][ab]XQ[aa:dd])');
  const after = JSON.parse(wasm.preview_continuation(JSON.stringify(setup), '["aa"]'));
  assert.deepEqual(after.targets, ['ab']);
  assert(!Object.hasOwn(after, 'target'));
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
  if (['repetition', 'balanced_pass_loop'].includes(trace.reason)) {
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
    assert.deepEqual(progress.sort(), textEntries(expected.initial).sort());
  }
}

// Preview, full analysis and practice replay must all stop at this ply.
const rulings = {
  'ko-005': [[[], 'Ko', {kind:'finite', attack:1, defense:2}, '1/4']],
  'ko-006': [[[], 'Ko', {kind:'finite', attack:2, defense:3}, '3/4']],
  'seki-001': [[[], 'Alive', {kind:'infinite'}]],
  'bent-001': [
    [[], 'Dead', {kind:'zero', escaped:false}],
    [['ab'], 'Ko', {kind:'zero', escaped:true}, '1/2'],
  ],
};

for (const fixture of fixtures) {
  assert.equal(fixture.spec_version, specVersion, fixture.id);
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
    assert.deepEqual(Object.fromEntries(textEntries(replayed.initial)), expectedMoves, id);
    continuations++;
    continue;
  }
  const sgf = fixture.sgf ?? await readFile(fixture.source, 'utf8');
  const canonical = JSON.parse(wasm.preview_sgf(sgf, undefined, false));
  const setup = JSON.stringify(editorSetup(canonical));
  assert.equal(canonical.golver_version, golverVersion);
  assert.equal(canonical.spec_version, specVersion);
  const valueOnly = JSON.parse(wasm.preview_setup(setup, true));
  const valueLine = JSON.parse(wasm.preview_value_line(setup));
  const notifiedMoves = [];
  const initialValues = JSON.parse(wasm.preview_initial_values(setup, undefined, progress => {
    const [point, value] = JSON.parse(progress);
    notifiedMoves.push([point, initialValueText(value)]);
  }));
  for (const result of [valueOnly, valueLine, initialValues]) {
    assert.equal(result.golver_version, golverVersion);
    assert.equal(result.spec_version, specVersion);
  }
  assert.deepEqual(readDiagram(initialValues.sgf), editorSetup(canonical), id);
  assert.equal(notifiedMoves.length, Object.keys(expectedMoves).length, `${id} initial value notifications`);
  assert.deepEqual(Object.fromEntries(notifiedMoves), expectedMoves, `${id} initial value notifications`);
  for (const [prefix, outcome, ruling, effectivePass] of rulings[id] ?? []) {
    const moves = [...prefix, null, null];
    for (const mode of [undefined, 'initial-values']) {
      const replay = path => JSON.parse(wasm.preview_continuation(setup, JSON.stringify(path), mode));
      const end = replay(moves);
      assert.equal(end.result, outcome, id);
      assert.equal(end.ko?.[0], effectivePass, id);
      assert.deepEqual(end.revisits, [{
        first_seen_at: prefix.length, after: moves.length, reason: 'balanced_pass_loop', ruling,
      }], id);
      assert.deepEqual(end.legal_moves, [], id);
      assert.throws(() => replay([...moves, null]), /終端/, id);
    }
  }
  if (id === 'ko-005') {
    // Captured from v1-web. The fragment identifies the link format, not the rules.
    const link = await readLink('#v1=eJw1jrsKwlAUBP_lVgoR0liIVWwVfELEZYrzuKmCnf8vibHY7WZnVVb7-0s7Lif1dAdVQ-aoOrJAHigCZaAadL3MUBgaDLmjcDRMCWSJPFEkykQ10ZA8bhP7vM6s_ZcXfjbYb2c2GUpfjPZ7UoN1acrxvGnbbWn0_oxjMxV8AUyhRLs');
    assert.deepEqual(link.setup, editorSetup(canonical));
    assert.deepEqual(link.moves, [null, null]);
    const restored = JSON.parse(wasm.preview_continuation(
      JSON.stringify(link.setup), JSON.stringify(link.moves)));
    assert.equal(restored.spec_version, canonical.spec_version);
    assert.deepEqual(restored.ko, ['1/4', '0']);
    assert.deepEqual(restored.legal_moves, []);
  }
  if (id === 'ko-001') {
    await verifySplit(setup, [], initialValues);
    const prefix = ['ba', 'ca'];
    const replayed = JSON.parse(wasm.preview_continuation(setup, JSON.stringify(prefix), 'initial-values'));
    await verifySplit(setup, prefix, replayed);
    const paid = JSON.parse(wasm.preview_continuation(setup, JSON.stringify([...prefix, ...prefix])));
    assert.equal(paid.revisits[0].reason, 'balanced_ko');
    assert.equal(paid.revisits[0].ruling, undefined);
    const url = await problemUrl('https://example.org/solver/', { sgf: initialValues.sgf, moves: prefix });
    const link = await readLink(new URL(url).hash);
    const restored = JSON.parse(wasm.preview_continuation(
      JSON.stringify(link.setup), JSON.stringify(link.moves), 'initial-values'));
    for (const key of ['board', 'turn', 'legal_moves', 'revisits', 'initial', 'result', 'ko']) {
      assert.deepEqual(restored[key], replayed[key], key);
    }
  }
  // A first-move value need not identify its ruling. Verify one optimal
  // continuation at build time so opening details never trigger a second search.
  for (const [move, score] of initialValues.initial) {
    if (!score.ko) continue;
    const prefix = [move === 'pass' ? null : move];
    const child = JSON.parse(wasm.preview_continuation(setup, JSON.stringify(prefix), 'value-line'));
    assert.deepEqual(child.ko, score.ko, id);
    const path = [...prefix, ...child.trace.steps.map(step => step.point)];
    const end = JSON.parse(wasm.preview_continuation(setup, JSON.stringify(path)));
    assert.deepEqual(end.legal_moves, [], id);
    assert.deepEqual(end.ko, score.ko, id);
    const ruling = end.revisits.at(-1).ruling;
    assert.deepEqual(child.trace.ruling, ruling, id);
    if (ruling) assert(!score.ko[1].includes('/'), id);
    score.lineRuling = ruling ?? null;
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
    if (allMoves) assert.deepEqual(Object.fromEntries(textEntries(verified.initial)), expectedMoves, label);
    else assert.equal(verified.initial, null, label);
    if (hasTrace) {
      verifyTrace(canonical, trace, label);
      const played = trace.steps.map(step => step.point);
      const end = JSON.parse(wasm.preview_continuation(setup, JSON.stringify(played)));
      assert.deepEqual(end.legal_moves, [], label);
      assert.equal(initialValueText(end), displayValue(value), label);
      assert.deepEqual(trace.ruling, end.revisits?.at(-1)?.ruling, label);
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
  const { targets } = canonical;
  const [x, y] = [...targets[0]].map(c => c.charCodeAt(0) - 97);
  const entry = {
    title, url, spec_version: specVersion, turn: canonical.turn, targets, target_color: canonical.board[y * canonical.size + x].color,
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
