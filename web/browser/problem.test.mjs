import { test } from 'node:test';
import assert from 'node:assert/strict';
import { deflateSync } from 'node:zlib';
import { distinctTargets, toggleTarget } from './setup.js';
import { maxFileBytes, problemUrl, readDiagram, readLink, readSavedProblems, withLine } from './problem.js';

const sgf = '(;SZ[3]PL[W]AB[ba]AW[aa]TR[aa]XQ[ab][ca])';
const root = 'https://example.org/golver/';
const problem = { sgf, title: '白の死活', moves: [null, 'ab'] };

test('import only the first setup, ignoring comments, moves and variations', () => {
  const setup = readDiagram(String.raw`(;C[AB[aa\] PL[W\]]SZ[3]AW[aa:bb];B[cc](;W[bc])(;W[cb]))`);
  assert.equal(setup.turn, 'B');
  assert.equal(setup.size, 3);
  assert.equal(setup.board.map(s => s?.color ?? '.').join(''), 'WW.WW....');
  assert.deepEqual(setup.targets, []);
  assert.equal(setup.move_points, null);
  assert.equal(readDiagram('(;AB[ss])').size, 19);
});

test('keep one target per chain and distinguish empty and missing areas', () => {
  const setup = readDiagram(sgf);
  assert.deepEqual(setup.targets, ['aa']);
  assert.equal(setup.turn, 'W');
  assert.deepEqual(setup.move_points, ['ab','ca']);
  assert.deepEqual(readDiagram('(;AB[bb][aa]TR[aa][bb])').targets, ['aa','bb']);
  assert.deepEqual(readDiagram('(;AB[aa][ab][bb]TR[ab][aa][bb])').targets, ['ab']);
  assert.deepEqual(readDiagram('(;AB[aa]AW[bb]TR[aa][bb])').targets, []);
  assert.deepEqual(readDiagram('(;AB[aa]TR[aa][bb])').targets, []);
  assert.deepEqual(readDiagram('(;AB[aa]TR[bb])').targets, []);
  assert.deepEqual(readDiagram('(;AB[aa]XQ[])').move_points, []);
  assert.equal(readDiagram('(;AB[aa])').move_points, null);
});

test('reject invalid diagrams without inferring a problem from a move sequence', () => {
  for (const input of ['(;B[aa])','(;AB[aa]AW[aa])','(;SZ[3]AB[ad])','(;AB[zz])',
    '(;AB[aa]TR[1a])','(;AB[aa]XQ[a1])','(;AB[Aa])',
    '(;GM[2]AB[aa])','(;AB[aa]PL[X])','(;SZ[20]AW[aa])','(;AB[aa]C[broken)','(;AW[bb:aa])']) {
    assert.throws(() => readDiagram(input), Error, input);
  }
});

test('export a line from the starting player, retaining passes', () => {
  assert.equal(withLine(sgf, 'W', problem.moves), sgf.slice(0,-1) + ';W[];B[ab])');
  assert.equal(withLine(sgf, 'W', []), sgf);
});

test('sharing keeps the page, active tab and current moves, including passes', async () => {
  for (const page of ['solver/', 'practice/play/', 'practice/corner4/']) {
    for (const moves of [[], problem.moves, ['ab',null,null]]) {
      for (const analysis of page === 'solver/' ? [false] : [false,true]) {
        const url = new URL(await problemUrl(root+page+'?lang=ja&edit=1#old', {...problem,moves,analysis}));
        assert.equal(url.pathname, '/golver/'+page);
        assert.equal(url.search, '');
        const link = await readLink(url.hash);
        assert.equal(link.title, problem.title);
        assert.equal(link.sgf, sgf);
        assert.deepEqual(link.setup, readDiagram(sgf));
        assert.deepEqual(link.moves, moves);
        assert.equal(link.analysis, analysis);
      }
    }
  }
});

test('links created before the tab flag still open', async () => {
  const data = JSON.stringify([sgf,problem.title,[]]);
  const link = await readLink('#v1='+deflateSync(data).toString('base64url'));
  assert.deepEqual(link.moves, []);
  assert.equal(link.analysis, false);
});

test('reject corrupt, oversized and out-of-area link data', async () => {
  await assert.rejects(readLink('#v1=not-valid'));
  await assert.rejects(readLink('#v1=' + deflateSync(' '.repeat(20000)).toString('base64url')));
  const url = new URL(await problemUrl(root+'solver/', {sgf, moves:['bb']}));
  await assert.rejects(readLink(url.hash));
});

test('measure the size limit on pasted SGF in UTF-8 bytes', () => {
  const base = '(;AB[aa]C[白])';
  const padding = ' '.repeat(maxFileBytes - Buffer.byteLength(base));
  assert.equal(readDiagram(base + padding).size, 19);
  assert.throws(() => readDiagram(base + padding + ' '), RangeError);
});

test('do not silently discard moves or unknown fields when opening a link', async () => {
  for (const payload of [['(;AB[aa]TR[aa])','',[null]], [sgf,'',[],'analysis','extra']]) {
    await assert.rejects(readLink('#v1=' + deflateSync(JSON.stringify(payload)).toString('base64url')));
  }
});

test('allow displaying recoverable problems but never overwrite unreadable data', () => {
  const entry = { id: 'saved-1', title: problem.title, sgf };
  const mixed = JSON.stringify([entry, null]);
  assert.deepEqual(readSavedProblems(mixed), [entry]);
  const options = { forSave: true };
  for (const raw of [mixed, '{', '{}', 'null']) {
    assert.throws(() => readSavedProblems(raw, options));
  }
  assert.deepEqual(readSavedProblems(null, options), []);
  assert.deepEqual(readSavedProblems(JSON.stringify([entry]), options), [entry]);
});

test('toggle same-color targets by chain and keep only the first mark after an edit joins them', () => {
  const setup = readDiagram('(;SZ[4]AW[aa][ab][ca]AB[dd])');
  const tap = i => { setup.targets = toggleTarget(setup, i); };
  tap(0);
  tap(2);
  assert.deepEqual(setup.targets, ['aa','ca']);
  assert.equal(toggleTarget(setup, 15), null);
  tap(4);
  assert.deepEqual(setup.targets, ['ab','ca']);
  tap(4);
  assert.deepEqual(setup.targets, ['ca']);
  tap(0);
  setup.board[1] = {color:'W'};
  assert.deepEqual(distinctTargets(setup.board, setup.size, setup.targets), ['ca']);
  assert.deepEqual(setup.targets, ['ca','aa']);
});

test('ambiguous SGF marks can be edited but cannot be shared as a valid target set', async () => {
  for (const marks of ['[aa][ba]', '[aa][ca]']) {
    const sgf = '(;SZ[3]AB[aa]AW[ba]TR'+marks+'XQ[aa:cc])';
    assert.deepEqual(readDiagram(sgf).targets, []);
    const url = new URL(await problemUrl(root+'solver/', {sgf, moves:[]}));
    await assert.rejects(readLink(url.hash));
  }
});

test('multiple targets survive sharing while collection links still require a published SGF', async () => {
  const sgf = '(;SZ[9]PL[W]AB[aa][ca]TR[aa][ca]XQ[aa:ed])';
  const url = new URL(await problemUrl(root+'practice/corner5x4/', {sgf, moves:['ba', null]}));
  const solver = await readLink(url.hash);
  assert.deepEqual(solver.setup.targets, ['aa', 'ca']);
  assert.deepEqual(solver.moves, ['ba',null]);
  await assert.rejects(readLink(url.hash, [{sgf: problem.sgf}]));
  const link = await readLink(url.hash, [{sgf}]);
  assert.equal(link.sgf, sgf);
  assert.deepEqual(link.moves, ['ba', null]);
});
