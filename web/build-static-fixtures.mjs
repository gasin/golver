import assert from 'node:assert/strict';
import { readFile, readdir, unlink, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { checkNativeTraces } from './check-native-traces.mjs';
import { editorSetup, koThreatsForTrace, setupSgf } from './static-preview/setup.js';

const output = resolve(process.argv[2]);
let input = '';
for await (const chunk of process.stdin.setEncoding('utf8')) input += chunk;
const { fixtures, native_traces } = JSON.parse(input);
const ready = await import(pathToFileURL(resolve(output, 'wasm/tsumego_wasm.js')));
await ready.default({ module_or_path: await readFile(resolve(output, 'wasm/tsumego_wasm_bg.wasm')) });

const titles = {
  one_move_capture: 'アタリ',
  ordinary_ko_model: '本コウ',
  two_stage_ko_reference: '二段コウ',
  false_two_stage_ko_reference: '偽二段コウ',
  one_approach_ko_reference: '一手ヨセコウ',
  one_approach_two_stage_ko_reference: '一手ヨセ二段コウ',
  mannen_ko_reference: '万年コウ',
  bent_four_reference: '隅の曲がり四目',
  ko_bent_four: 'コウ付きの曲がり四目',
  pass_clears_ko_ban: 'コウの取り返しを見送るパス',
  seki_pass_settlement: 'セキ',
  '6x6_life': '6路盤の死活',
  six_by_six_ko: '6路盤のコウ',
};
// Only representative starting positions appear in the problem picker.
const presets = ['one_move_capture', 'seki_pass_settlement', 'ordinary_ko_model', 'two_stage_ko_reference',
  'one_approach_ko_reference', 'mannen_ko_reference', 'bent_four_reference',
  'ko_bent_four', 'false_two_stage_ko_reference', 'six_by_six_ko'];
const comparisonTitles = {
  'mannen_ko_reference.sgf': '万年コウ（攻め番）',
  'mannen_ko_reference--black_target_black_first.sgf': '万年コウ（守り番）',
  'two_stage_ko_reference.sgf': '二段コウ（黒番）',
  'two_stage_ko_reference--white_first.sgf': '二段コウ（白番）',
};
const comparisonScenarios = {
  two_stage_ko_reference: {
    white_first: {
      to_play: 'W',
      infinite_pass: {
        status: 'Ko', pass_difference: 0, ko_threat_difference: -1,
        passes: [], ko_threats: ['B', 'W', 'B'],
      },
    },
  },
};
const index = [];
const examples = new Map();
const comparison = [];
let checked = 0;
for (const { slug, source, scenarios: fixtureScenarios, expected } of fixtures) {
  const scenarios = { ...fixtureScenarios, ...comparisonScenarios[slug] };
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
    assert.equal(setupSgf(setup), normalized, `${label}: editable SGF serialization`);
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
    const order = presets.indexOf(slug);
    const preset = name === 'base' && order !== -1 ? { order } : undefined;
    const entry = { title, turn, target, target_color: board[y * size + x].color, url: `./examples/${file}`, result, ko, search_work, preset };
    index.push(entry);
    const comparisonTitle = comparisonTitles[file];
    if ((preset || comparisonTitle) && result !== 'Unknown') {
      let scene;
      if (result === 'Ko' && trace.first_ko_or_pass !== undefined) {
        const index = trace.first_ko_or_pass;
        const step = trace.steps[index];
        scene = {
          ...step,
          move_number: index + 1,
          before: step.point === null ? undefined : trace.steps[index - 1]?.board ?? board,
        };
      }
      comparison.push({
        id: file.slice(0, -4), title: comparisonTitle ?? title, turn, target,
        target_color: entry.target_color, result, ko, size,
        board, move_points: setup.move_points, scene,
      });
    }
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
const neutral = {
  title: '中立のコウ', result: 'Ko', target_color: 'B',
  ko: { pass_difference: 0, ko_threat_difference: 0, passes: [], ko_threats: [] },
  reference: true,
};
const comparable = [...comparison, neutral];
const ranks = JSON.parse(ready.rank_preview_values(JSON.stringify(comparable)));
const ordered = comparable.map((entry, index) => ({ ...entry, rank: ranks[index] }));
ordered.sort((left, right) => left.rank - right.rank);
await writeFile(resolve(output, 'examples/comparison.json'), JSON.stringify(ordered) + '\n');
console.log(`Checked ${checked} Wasm fixture expectations (${index.length} static preview fixtures)`);
