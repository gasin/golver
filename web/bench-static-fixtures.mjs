import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { performance } from 'node:perf_hooks';
import { editorSetup } from './browser/setup.js';

const runs = Number(process.argv[2] ?? 5);
assert.ok(Number.isSafeInteger(runs) && runs > 0, 'expected a positive run count');

const output = new URL('./dist-static/v3/', import.meta.url);
const wasm = await import(new URL('wasm/tsumego_wasm.js', output));
await wasm.default({ module_or_path: await readFile(new URL('wasm/tsumego_wasm_bg.wasm', output)) });
const fixtures = JSON.parse(await readFile(new URL('examples/index.json', output), 'utf8'));
assert.ok(fixtures.length > 0, 'build the browser site before benchmarking');

const results = [];
for (const fixture of fixtures) {
  assert.equal(fixture.spec_version, wasm.spec_version(), fixture.url);
  const sgf = await readFile(new URL(fixture.url, output), 'utf8');
  const setup = editorSetup(JSON.parse(wasm.preview_sgf(sgf, undefined, false)));
  const { turn, targets } = setup;
  const input = JSON.stringify(setup);
  const samples = [];
  // One untimed calculation warms up the same code path before measuring it.
  for (let run = 0; run <= runs; run++) {
    const start = performance.now();
    const actual = JSON.parse(wasm.preview_initial_values(input));
    const elapsed = performance.now() - start;
    assert.equal(actual.result, fixture.result, fixture.url);
    assert.deepEqual(actual.ko, fixture.ko, fixture.url);
    assert.deepEqual(actual.search_work, fixture.search_work, fixture.url);
    if (run > 0) samples.push(elapsed);
  }
  samples.sort((left, right) => left - right);
  const middle = Math.floor(samples.length / 2);
  const median = samples.length % 2 ? samples[middle] : (samples[middle - 1] + samples[middle]) / 2;
  results.push({
    fixture: fixture.url,
    title: fixture.title,
    turn,
    targets,
    result: fixture.result,
    ...fixture.search_work,
    median_ms: Number(median.toFixed(3)),
  });
}

console.log(JSON.stringify({ engine: 'Wasm', spec_version: wasm.spec_version(), node: process.version, runs, results }, null, 2));
