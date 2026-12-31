// Build inputs: catalog entries and raw generator runs share the same setup
// checks. Building the site replays plans without solving the openings.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { initialValueText } from '../browser/initial-values.js';
import { bestMoves } from '../browser/practice-reply.js';
import { checkBook, loadBooks, serializeBooks } from './books.mjs';
import { planReplies, shortestLine } from './plan.mjs';
import { blackChains } from './targets.mjs';

const readJSON = file => JSON.parse(readFileSync(file, 'utf8'));
const root = new URL('../../collections/', import.meta.url);

export function catalog() {
  const entries = readJSON(new URL('index.json', root));
  const ids = new Set();
  assert(entries.length);
  for (const {id} of entries) {
    assert(typeof id === 'string' && /^[a-z0-9-]+$/.test(id) && !ids.has(id), id);
    ids.add(id);
  }
  return entries;
}

function setupFor(wasm, {id, sgf}, {width, height = width}) {
  const {board, size, turn, targets, move_points} = JSON.parse(wasm.preview_sgf(sgf, undefined, false));
  const inCorner = p => p.charCodeAt(0) - 97 < width && p.charCodeAt(1) - 97 < height;
  assert.equal(size, 9, id);
  assert.deepEqual(targets, blackChains(board, size, targets[0]), id);
  assert(targets.every(inCorner), id);
  assert.equal(move_points.length, width * height, id);
  assert(move_points.every(inCorner), id);
  return {board, size, turn, targets, move_points};
}

function solvePlan(answer, replay) {
  let value;
  function read(path) {
    const state = replay(path, 'initial-values');
    assert.equal(initialValueText(state), answer.value, answer.id);
    if (!path.length) value = {result: state.result, ko: state.ko};
    return bestMoves(state);
  }
  const {book, run} = planReplies(read);
  // Generator records also include the forced run and first choice width.
  if (answer.score !== undefined) {
    assert.equal(run.forced + 1, answer.score, answer.id);
    assert.equal(run.width, answer.width || Infinity, answer.id);
  }
  const shortest = shortestLine(book, read, path => !replay(path).legal_moves.length);
  return {value, book, shortest};
}

function prepare(wasm, collection, {puzzles, expected, minForced}, getPlan, verifyMoves = false) {
  const {width, height = width} = collection;
  assert([width, height].every(n => Number.isInteger(n) && n >= 2 && n < 9));
  const answers = new Map(expected.map(row => [row.id, row]));
  const seen = new Set();
  assert(puzzles.length && puzzles.length === expected.length && answers.size === expected.length);
  return puzzles.map(puzzle => {
    const {id, sgf} = puzzle;
    assert(typeof id === 'string' && /^[a-zA-Z0-9-]+$/.test(id), id);
    const answer = answers.get(id);
    assert(answer && !seen.has(sgf), 'Missing answer or duplicate puzzle '+id);
    answers.delete(id);
    seen.add(sgf);
    const position = setupFor(wasm, puzzle, collection);
    const setup = JSON.stringify(position);
    const replay = (path, mode) => JSON.parse(wasm.preview_continuation(setup, JSON.stringify(path), mode));
    const plan = getPlan(answer, replay);
    checkBook(answer, plan, replay, minForced, verifyMoves);
    const stones = position.board.map(p => p?.color ?? '.').join('');
    return {id, sgf, turn: position.turn, stones, plan};
  });
}

export function checkRun(run, specVersion, id) {
  assert.equal(run.spec_version, specVersion, id + ': incompatible rules version');
  // Revision 1 used the same threshold but also rejected short finishes.
  assert.equal(run.screen_revision, 2, id + ': incompatible screening revision');
  assert.equal(run.min_forced_decisions, 3, id + ': incompatible forced decision threshold');
}

function readCollection(collection, wasm) {
  const base = new URL(collection.id+'/', root);
  const puzzles = readJSON(new URL('puzzles.json', base));
  const expected = readJSON(new URL('expected.json', base));
  const run = readJSON(new URL('run.json', base));
  checkRun(run, wasm.spec_version(), collection.id);
  assert.equal(puzzles.length, run.counts.kept);
  assert.equal(run.all_initial_chains, true);
  assert.equal(run.require_same_joint_opening, true);
  assert.equal(run.counts.unresolved ?? 0, 0);
  assert.equal(Object.values(run.counts).reduce((sum, n) => sum + n, 0), run.positions);
  assert.equal(run.width ?? 4, collection.width);
  return {puzzles, expected, minForced: run.min_forced_decisions, file: new URL('replies.json', base)};
}

// Do not consult stored plans. They can still replay successfully when
// a second optimal opening has appeared.
export function checkOpenings(wasm, collection) {
  const { puzzles, expected } = readCollection(collection, wasm);
  const answers = new Map(expected.map(row => [row.id, row]));
  assert.equal(answers.size, expected.length);
  for (const puzzle of puzzles) {
    const id = collection.id + '/' + puzzle.id;
    const answer = answers.get(puzzle.id);
    assert(answer, id);
    answers.delete(puzzle.id);
    const setup = JSON.stringify(setupFor(wasm, puzzle, collection));
    const state = JSON.parse(wasm.preview_continuation(setup, '[]', 'initial-values'));
    assert.equal(initialValueText(state), answer.value, id);
    assert.deepEqual(bestMoves(state), [answer.first], id);
  }
  assert.equal(answers.size, 0, collection.id);
  return puzzles.length;
}

export function compileReplies(wasm, collection) {
  const data = readCollection(collection, wasm);
  const positions = prepare(wasm, collection, data, solvePlan);
  writeFileSync(data.file, serializeBooks(positions, wasm.spec_version()));
  return positions.length;
}

export function replayCollection(wasm, collection, verifyMoves = false) {
  const data = readCollection(collection, wasm);
  const plans = loadBooks(data.puzzles, readJSON(data.file), collection.id, wasm.spec_version());
  return prepare(wasm, collection, data, ({id}) => {
    assert(Object.hasOwn(plans, id), id);
    return plans[id];
  }, verifyMoves);
}

export function reviewRun(wasm, dir) {
  const run = readJSON(join(dir, 'run.json'));
  checkRun(run, wasm.spec_version(), dir);
  const width = run.width ?? 4;
  assert(width === 4 || width === 5);
  const collection = {width, height: 4, title: {ja: '隅の'+width+'×4', en: width+'×4 corner'}};
  const records = readFileSync(join(dir, 'puzzles.jsonl'), 'utf8').trim().split('\n').map((line, i) => {
    const {sgf, value, solution, score, stop} = JSON.parse(line);
    return {id: 'run-'+(i+1), sgf, value, first: solution[0], score, width: stop.length};
  });
  const data = {puzzles: records, expected: records, minForced: run.min_forced_decisions};
  const positions = prepare(wasm, collection, data, solvePlan);
  return {collection, positions};
}
