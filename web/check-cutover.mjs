// Exercise both generations against the files in one Pages deployment.
// An already-open v1 tab retains the old HTML, including its practice plans.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';

const site = new URL('./dist-static/', import.meta.url);
const previous = pathToFileURL(resolve(process.argv[2]) + '/');
const read = url => readFileSync(url, 'utf8');
globalThis.fetch = url => new Response(readFileSync(url), {headers:{'Content-Type':'application/wasm'}});
let response;
globalThis.self = {postMessage(data) { response = data; }};

for (const [html, prefix, fields, plies] of [[previous, '', 4, 16], [site, 'v2/', 5, 9]]) {
  const solver = read(new URL('solver/index.html', html));
  assert(solver.includes('src="./'+prefix+'preview.js"'));
  const ko = JSON.parse(read(new URL(prefix+'examples/ko-001.initial-values.solution.json', site)));
  assert.equal(ko.ko.length, fields);
  assert.deepEqual(ko.ko.slice(-2), ['0','1/4']);

  const page = read(new URL('practice/corner4/index.html', html));
  const worker = page.match(/new Worker\('([^']+)'/)[1];
  const url = new URL(worker, new URL('practice/corner4/', site));
  assert.equal(url.href, new URL(prefix+'practice/worker.js', site).href);
  await import(url);
  const puzzles = JSON.parse(page.match(/^const puzzles = (.*);$/m)[1]);
  const {sgf, plan} = puzzles.find(p => p.id === 'corner4-f082-da-W');
  const moves = ['cd','cc','bb','bc','ba','ad','aa',null,null,null,'ac',null,'ca','ab','ac','ab'];
  response = undefined;
  await self.onmessage({data: {sgf, plan, moves: moves.slice(0, plies), restore:'practice'}});
  assert(!response.error, response.error);
  const end = response.restored.line.at(-1);
  assert(!end.wrong);
  assert.equal(end.moves.length, plies);
  assert.equal(end.current.value.length, fields + 1);
  assert.equal(end.current.legal.length, 0);
}
console.log('Verified v1 and v2 tabs against the same deployment');
