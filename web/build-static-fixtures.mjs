import assert from 'node:assert/strict';
import { readFile, readdir, unlink, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { checkNativeTraces } from './check-native-traces.mjs';
import { editorSetup, koThreatsForTrace } from './static-preview/setup.js';

const output = resolve(process.argv[2]);
let input = '';
for await (const chunk of process.stdin.setEncoding('utf8')) input += chunk;
const { fixtures, native_traces } = JSON.parse(input);
const ready = await import(pathToFileURL(resolve(output, 'wasm/tsumego_wasm.js')));
await ready.default({ module_or_path: await readFile(resolve(output, 'wasm/tsumego_wasm_bg.wasm')) });

const titles = {
  one_move_capture: '一手で取る',
  ordinary_ko_model: '本コウ',
  two_stage_ko_reference: '二段コウ',
  false_two_stage_ko_reference: '偽二段コウ',
  one_approach_ko_reference: '一手ヨセコウ',
  one_approach_two_stage_ko_reference: '一手ヨセ二段コウ',
  mannen_ko_reference: '万年コウ',
  bent_four_reference: '隅の曲がり四目',
  pass_wait_ko: '5路盤のパス待ち',
  pass_clears_ko_ban: 'コウの取り返しを見送るパス',
  seki_pass_settlement: 'セキ',
  '6x6_life': '6路盤の死活',
};
// Only representative starting positions appear in the problem picker.
const presets = {
  one_move_capture: { order: 0, description: '隅の白石をどう取るかを調べる、小さな例題です。' },
  seki_pass_settlement: { order: 1, description: '互いに相手の石を先に取れないセキの例です。' },
  ordinary_ko_model: { order: 2, description: '取り返しにコウ材が必要になる、基本のコウです。' },
  two_stage_ko_reference: { order: 3, description: '決着までに二つの段階を踏むコウです。' },
  one_approach_ko_reference: { order: 4, description: 'コウを取り切る前に一手ヨセる必要がある局面です。' },
  mannen_ko_reference: { order: 5, description: '仕掛ける手順とパスの扱いが関わるコウです。' },
  bent_four_reference: { order: 6, description: '隅に曲がり四目が残る形です。' },
};
const index = [];
const examples = new Map();
let checked = 0;
for (const { slug, source, scenarios, expected } of fixtures) {
  const sgf = await readFile(source, 'utf8');
  const base = JSON.parse(ready.preview_sgf(sgf, undefined, false));
  if (base.move_points === null) continue;
  const expectedByPosition = new Map();
  if (expected) expectedByPosition.set(`${base.turn}:${base.target}`, expected);
  for (const variant of Object.values(scenarios)) {
    const key = `${variant.to_play ?? base.turn}:${variant.target ?? base.target}`;
    if (expectedByPosition.has(key)) {
      assert.deepEqual(variant.infinite_pass, expectedByPosition.get(key), `${slug}: conflicting expectations for ${key}`);
    }
    expectedByPosition.set(key, variant.infinite_pass);
  }
  const variants = new Set();
  for (const [name, variant] of [['base', {}], ...Object.entries(scenarios)]) {
    const { size, board } = base;
    const turn = variant.to_play ?? base.turn;
    const target = variant.target ?? base.target;
    const key = `${turn}:${target}`;
    if (variants.has(key)) continue;
    variants.add(key);
    const setup = editorSetup({ ...base, turn, target });
    const { sgf: normalized, result, ko, trace, search_work } = JSON.parse(ready.preview_setup(JSON.stringify(setup), true));
    const expected = expectedByPosition.get(key);
    const label = `${slug} (${turn}, ${target})`;
    if (expected) {
      const { status, ...expectedKo } = expected;
      assert.equal(result, status, label);
      assert.deepEqual(ko, status === 'Ko' ? expectedKo : null, label);
      checked += 1;
    }
    assert.equal(search_work.evaluations, search_work.normal + search_work.pass_adjudication, label);
    assert.ok(search_work.evaluations <= search_work.limit, `${label}: move limit exceeded`);
    if (result === 'Unknown') {
      assert.equal(trace, null, label);
      assert.equal(search_work.evaluations, search_work.limit, label);
    } else {
      assert.ok(trace, `${label}: missing trace`);
      assert.ok(['board', 'repetition', 'passes'].includes(trace.reason), `${label}: unknown trace end`);
      let previousIntervalEnd = -1;
      for (const start of trace.infinite_passes) {
        assert.ok(Number.isInteger(start) && start > previousIntervalEnd, label);
        assert.equal(trace.steps[start]?.point, null, `${label}: interval must start with a pass`);
        assert.equal(trace.steps[start + 1]?.point, null, `${label}: interval must contain two passes`);
        previousIntervalEnd = start + 1;
      }
      if (ko && trace.reason === 'repetition') {
        const koThreats = koThreatsForTrace(board, trace.steps);
        assert.deepEqual(trace.steps.filter((_, i) => koThreats[i]).map(step => step.color), ko.ko_threats,
          `${label}: replayed ko threat consumption`);
      }
      let previous = board;
      let consecutivePasses = 0;
      for (const [ply, step] of trace.steps.entries()) {
        assert.equal(step.color, ply % 2 === 0 ? turn : (turn === 'B' ? 'W' : 'B'), label);
        assert.equal(step.board.length, board.length, label);
        if (step.point === null) {
          consecutivePasses++;
          if (consecutivePasses >= 4) {
            // A ko-clearing pass can precede the marked pair and its final pass.
            assert.equal(consecutivePasses, 4, `${label}: fifth consecutive pass at ply ${ply + 1}`);
            assert.ok(trace.infinite_passes.includes(ply - 2), `${label}: four passes require the interval to start on the second`);
          }
          assert.deepEqual(step.board, previous, `${label}: pass changed the board`);
        } else {
          consecutivePasses = 0;
          assert.ok(setup.move_points.includes(step.point), `${label}: move outside XQ`);
        }
        previous = step.board;
      }
      if (trace.reason === 'repetition') {
        const earlier = trace.first_seen_at;
        assert.ok(Number.isInteger(earlier) && earlier >= 0 && earlier < trace.steps.length, label);
        assert.deepEqual(previous, earlier === 0 ? board : trace.steps[earlier - 1].board, label);
      }
    }
    const title = titles[slug] ?? slug;
    const [x, y] = [...target].map(c => c.charCodeAt(0) - 97);
    const file = name === 'base' ? `${slug}.sgf` : `${slug}--${name}.sgf`;
    examples.set(file, normalized + '\n');
    const preset = name === 'base' && Object.hasOwn(presets, slug) ? presets[slug] : undefined;
    index.push({ title, turn, target, target_color: board[y * size + x].color, url: `./examples/${file}`, result, ko, search_work, preset });
  }
}
assert.ok(checked > 0, 'no static preview fixture expectations checked');
if (native_traces !== null) checkNativeTraces(ready, native_traces);
const priorities = new Map(Object.values(titles).map((title, index) => [title, index]));
const priority = title => priorities.get(title) ?? priorities.size;
index.sort((a, b) => priority(a.title) - priority(b.title) || a.title.localeCompare(b.title, 'ja'));
for (const [file, sgf] of examples) await writeFile(resolve(output, 'examples', file), sgf);
for (const entry of await readdir(resolve(output, 'examples'), { withFileTypes: true })) {
  if (entry.isFile() && entry.name.endsWith('.sgf') && !examples.has(entry.name)) {
    await unlink(resolve(output, 'examples', entry.name));
  }
}
await writeFile(resolve(output, 'examples/index.json'), JSON.stringify(index, null, 2) + '\n');
console.log(`Checked ${checked} Wasm fixture expectations (${index.length} static preview fixtures)`);
