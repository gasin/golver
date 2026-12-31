import { test } from 'node:test';
import assert from 'node:assert/strict';
import { compareValues } from '../browser/initial-values.js';
import { bestMoves, chooseReply, historyKey } from '../browser/practice-reply.js';

import { analysisLine, replayLine } from './analysis.js';
import { evaluatedMoves } from '../browser/practice-evaluation.js';
import { moveEvaluation } from '../browser/move-evaluation.js';
import { checkBook, loadBooks, serializeBooks } from './books.mjs';
import { planReplies, practiceOrder, shortestLine } from './plan.mjs';
import { blackChains } from './targets.mjs';
import { checkRun } from './collection.mjs';

test('reject old selections even with matching rules and three forced decisions', () => {
  const run = {spec_version:'current', screen_revision:2, min_forced_decisions:3};
  checkRun(run, 'current', 'corner4');
  for (const screen_revision of [undefined, 1, '2', 3]) {
    assert.throws(() => checkRun({...run, screen_revision}, 'current', 'corner4'), /screening revision/);
  }
  assert.throws(() => checkRun(run, 'other', 'corner4'), /rules version/);
  assert.throws(() => checkRun({...run, min_forced_decisions:2}, 'current', 'corner4'), /threshold/);
});

test('practice marks each initial black chain once, comparison point first', () => {
  const board = [...'B..B' + 'B.B.' + '..BB' + 'W...'].map(color => ({color}));
  assert.deepEqual(blackChains(board, 4, 'cb'), ['cb', 'aa', 'da']);
  assert.throws(() => blackChains(board, 4, 'ad'));
});

function compile(tree) {
  return planReplies(path => path.length
    ? tree[path.slice(1).map(m => m ?? 'pass').join('/')] ?? []
    : ['dd']);
}

test('accept all exact ties including pass and compare both ko components', () => {
  const same = {result: 'Ko', ko: ['0', '-1/2']};
  const worse = {result: 'Ko', ko: ['0', '-1']};
  const state = {
    ...same,
    initial: [['cc', same], ['dd', worse], ['pass', same]],
  };
  assert.deepEqual(bestMoves(state), ['cc', null]);
  assert.throws(() => bestMoves({ ...state, initial: [['cc', {result:'Unknown'}]] }));
  assert.throws(() => bestMoves({ ...state, initial: [], legal_moves: [null] }));
});

test('compare effective passes exactly before ko threats', () => {
  const ko = (...values) => ({result:'Ko', ko:values});
  assert.throws(() => compareValues(ko('0','0','0','0','0'), ko('0','0')), /Invalid ko/);
  assert.ok(compareValues(ko('5/4','-1'), ko('1','9')) > 0);
  assert.ok(compareValues(ko('5/4','-1'), ko('5/4','0')) < 0);
  assert.ok(compareValues(ko('9007199254740993/9007199254740992','0'), ko('1','1')) > 0);
});

test('maximize consecutive forced player moves, ignoring opponent width', () => {
  const {run,book} = compile({
    '': ['aa','bb'], aa: ['ab'], bb: ['ab'],
    'aa/ab': ['ba'], 'bb/ab': ['ba','bc','bd'],
    'aa/ab/ba': ['cb','cc'], 'bb/ab/ba': ['cb','cc'], 'bb/ab/bc': ['cb'],
  });
  assert.equal(run.forced,2);
  assert.deepEqual(book.dd,['bb','aa']);
  assert.deepEqual(book.ddbbabbc,['cb']);
  assert.deepEqual(book.ddbbabbccb,[]);
  assert.equal(book.ddaa,undefined);
});

test('prefer a narrower next choice before breaking ties by pass count', () => {
  const tree = {
    '': ['aa','bb'], aa: ['cc'], bb: [null],
    'aa/cc': ['ca'], 'bb/pass': ['ca'],
    'aa/cc/ca': ['ab','ac','ad'], 'bb/pass/ca': ['ab','ac'],
  };
  assert.equal(compile(tree).book.dd[0], 'bb');
  tree['aa/cc/ca'] = ['ab','ac'];
  assert.equal(compile(tree).book.dd[0], 'aa');
});

test('read every correct player choice and store independent continuations', () => {
  const tree = {
    '': ['aa','bb'], aa: ['ca','cb'], bb: ['cb','ca'],
    'aa/ca': ['ba'], 'aa/ca/ba': ['dc'],
    'bb/ca': ['ba'], 'bb/ca/ba': ['dc'],
    'bb/cb': ['ba', null], 'bb/cb/pass': ['da'],
    'bb/cb/pass/da': ['bc'], 'bb/cb/pass/da/bc': ['ab','ac'],
    'bb/cb/pass/da/bc/ab': ['dd'],
  };
  const {book,run} = compile(tree);
  assert.equal(book.dd[0], 'bb');
  assert.deepEqual(run.profile.map(r=>r.forced),[1,1]);
  assert.deepEqual(book.ddbbca,['ba']);
  assert.deepEqual(book.ddbbcb,[null,'ba']);
  assert.deepEqual(book['ddbbcb--dabc'],['ab','ac']);
  assert.equal(book['ddbbcb--dabcab'],undefined);
  tree.bb.reverse();
  assert.deepEqual(compile(tree).run.path,run.path);
});

test('a continuing choice outranks a terminal, pass differs from a missing entry', () => {
  const {book} = compile({'':['aa',null], pass:['bb','cc']});
  assert.equal(book.dd[0],null);
  assert.deepEqual(book[historyKey(['dd',null])],['bb','cc']);
  assert.equal(book[historyKey([null,'dd'])],undefined);
  assert.deepEqual(book[historyKey(['dd',null,'bb'])],[]);
  assert.deepEqual(compile({'':[null,'bb','aa']}).book.dd[0],'aa');
  assert.throws(()=>planReplies(()=>['aa','bb']));
});

test('only break ties by immediate settlement after a mistake, including a pass', () => {
  const best = ['aa', null, 'bb'];
  assert.equal(chooseReply(best, false, () => assert.fail()), 'aa');
  assert.equal(chooseReply(best, true, move => move === null), null);
  assert.equal(chooseReply(best, true, () => false), 'aa');
  assert.equal(chooseReply([null], true, () => assert.fail()), null);
  assert.throws(() => chooseReply([], true, () => true));
  assert.throws(() => bestMoves({
    result:'Alive', legal_moves:['aa',null], initial:[['aa',{result:'Alive'}],['aa',{result:'Alive'}]],
  }));
});

test('reject a changed setup or a modified table and allow renumbering', () => {
  const positions = ['aa','bb'].map(id => ({id,sgf:'AB['+id+']',plan:{book:{'':[id]}}}));
  const stored = JSON.parse(serializeBooks(positions, '3.0.0'));
  assert.deepEqual(loadBooks([...positions].reverse(), stored, 'test', '3.0.0').aa, positions[0].plan);
  assert.throws(() => loadBooks([{...positions[0],sgf:'changed'},positions[1]], stored, 'test', '3.0.0'));
  for (const spec_version of [undefined, '1.0.0', '2.0.0', '3.0.0-draft.1']) {
    assert.throws(() => loadBooks(positions, {...stored, spec_version}, 'test', '3.0.0'), /Wrong rules/);
  }
  // Relabeling an old table cannot repair the digest.
  const old = JSON.parse(serializeBooks(positions, '3.0.0-draft.1'));
  assert.throws(() => loadBooks(positions, {...old, spec_version:'3.0.0'}, 'test', '3.0.0'), /Stale/);
  stored.plans.aa.book[''] = [null];
  assert.throws(() => loadBooks(positions, stored, 'test', '3.0.0'));
});

test('replay all branches and require three unique player decisions, even after pass', () => {
  const answer = {id:'test',first:'dd',value:'Alive'};
  const {book} = compile({
    '':['aa','ab'], aa:['bb'], 'aa/bb':[null], 'aa/bb/pass':['cc'],
    'aa/bb/pass/cc':['da'], 'aa/bb/pass/cc/da':['ab','ac'],
  });
  const replay = path => {
    const legal_moves = book[historyKey(path)];
    return {legal_moves, result:legal_moves.length ? null : 'Alive'};
  };
  const plan = {value:{result:'Alive'},book,shortest:shortestLine(book, assert.fail, assert.fail)};
  assert.throws(() => checkBook(answer, {...plan, shortest:['dd']}, replay, 3));
  checkBook(answer, plan, replay, 3);
  assert.throws(() => checkBook(answer, plan, replay, 4));
  assert.throws(() => checkBook(answer, plan, path => ({...replay(path),result:'Dead'}), 3));
  assert.throws(() => checkBook(answer, plan, () => ({legal_moves:[null]}), 3));
  delete book['ddaabb--ccdaac'];
  assert.throws(() => checkBook(answer, plan, replay, 3));
});

test('search past the second choice and follow only the selected automatic reply', () => {
  const book = {'':['aa'], aa:['bb',null], aabb:['ab','ac'], aabbab:['bc'], aabbac:['cb'],
    aabbabbc:['dd',null], aabbaccb:['cd',null]};
  const ends = path => {
    assert.notEqual(path[1], null);
    return path.length === 6 || (path.length === 5 && path[2] === 'ac');
  };
  // No need to solve siblings once a terminal exists at this depth.
  assert.deepEqual(shortestLine(book, assert.fail, ends), ['aa','bb','ac','cb','cd']);
  const longer = shortestLine(book, () => ['cc', null], path => path.length === 6);
  assert.deepEqual(longer, ['aa','bb','ab','bc','dd','cc']);
});

test('rank life and death by length, then ko by passes and length, with stable ties', () => {
  const position = (id, shortest, result = 'Ko') => ({id, plan:{shortest, value:{result}}});
  const input = [
    position('two', [null,null]),
    position('life', ['aa',null,null], 'Alive'),
    position('zero longer', ['aa','ba','ab']),
    position('one longer', ['aa',null,'ab']),
    position('zero', ['aa']),
    position('one', [null,'aa']),
    position('one tied', ['aa',null]),
    position('death', ['aa'], 'Dead'),
  ];
  assert.deepEqual(practiceOrder(input).map(p => p.id), [
    'death', 'life', 'zero', 'zero longer', 'one', 'one tied', 'one longer', 'two',
  ]);
  assert.equal(input[0].id, 'two');
});

test('analysis separates each reply without changing practice history or grading', () => {
  const history = [
    {moves: [], current: 'start'},
    {moves: ['aa', null], beforeReply: 'after aa', current: 'after pass', autoReply: 'ba', wrong: true},
    {moves: ['aa', null, 'cc'], current: 'settled'},
  ];
  const original = structuredClone(history);
  const line = analysisLine(history, false);
  assert.deepEqual(line, [
    {moves: [], current: 'start'},
    {moves: ['aa'], current: 'after aa'},
    {moves: ['aa', null], current: 'after pass'},
    {moves: ['aa', null, 'cc'], current: 'settled'},
  ]);
  line.pop();
  line.push({moves:['aa', null, 'dd'], current:'trial'});
  line.length = 1;
  assert.deepEqual(history, original);
  assert.deepEqual(analysisLine(history.slice(0,2), true).at(-1), {moves:['aa'], current:'after aa'});
});

test('analysis uses the same move colors as the solver for either side', () => {
  const ko = {result:'Ko', ko:['0','1'], initial:[]};
  assert.equal(moveEvaluation(ko, ko, true), 'best');
  assert.equal(moveEvaluation(ko, {result:'Ko', ko:['0','0']}, true), 'ko');
  assert.equal(moveEvaluation({result:'Alive',initial:[]}, {result:'Alive'}, false), 'loss');
  assert.equal(moveEvaluation({result:'Dead',initial:[]}, {result:'Dead'}, true), 'loss');
  assert.equal(moveEvaluation({result:'Dead',initial:[]}, {result:'Dead'}, false), 'best');
});

test('practice links restore changed replies, passes and grades without replacing moves', () => {
  const read = moves => ({best:['aa'],legal:['aa','bb',null],moves});
  const respond = moves => ({reply:'aa',current:read([...moves,'aa'])});
  const moves = ['bb',null,'aa','aa'];
  const {line, editingReply} = replayLine(moves,false,read,respond);
  assert.equal(editingReply,false);
  assert.equal(line.length,3);
  assert.deepEqual(line.at(-1).moves,moves);
  assert.equal(line.at(-1).wrong,true);
  assert.equal(line[1].autoReply,'aa');
  assert.deepEqual(line[1].beforeReply.moves,['bb']);
  assert.deepEqual(line[1].current.moves,['bb',null]);
  const choosing = replayLine(['aa'],false,read,respond);
  assert.equal(choosing.editingReply,true);
  assert.deepEqual(choosing.line.at(-1).beforeReply.moves,['aa']);
  const end = replayLine(['aa'],false,path=>path.length ? {best:[],legal:[]} : read(path),respond);
  assert.equal(end.editingReply,false);
  assert.deepEqual(end.line.at(-1).moves,['aa']);
  assert.throws(()=>replayLine(['aa','cc'],false,read,respond));
});

test('analysis links restore one position per move without playing automatic replies', () => {
  const read = moves => ({best:['aa'],legal:['aa',null],moves});
  const {line} = replayLine([null,'aa',null],true,read,()=>assert.fail('automatic reply'));
  assert.deepEqual(line.map(s=>s.moves),[[],[null],[null,'aa'],[null,'aa',null]]);
});

test('only analysis accepts partial scores and orders them for the player to move', () => {
  const state = {
    turn: 'W', result: 'Unknown', initial: null, legal_moves: ['aa', 'ab', 'ac', null],
    initial_progress: [['aa', {result:'Alive'}], ['pass', {result:'Ko', ko:['0','1']}],
      ['ab', {result:'Dead'}]],
  };
  const partial = evaluatedMoves(state, 'B', true);
  assert.equal(partial.incomplete, true);
  assert.deepEqual(partial.initial, [state.initial_progress[2], state.initial_progress[1], state.initial_progress[0]]);
  assert.deepEqual([...partial.marks], [['ab','best'], ['pass','ko'], ['aa','loss']]);
  assert.equal(partial.best, undefined);
  assert.throws(() => evaluatedMoves(state, 'B', false), /Incomplete move evaluation/);
});

test('a search with no scored moves differs from a settled position', () => {
  const state = {turn:'B', result:'Alive', legal_moves:[null], initial:null};
  const partial = evaluatedMoves(state, 'B', true);
  assert.equal(partial.incomplete, true);
  assert.deepEqual(partial.initial, []);
  assert.throws(() => evaluatedMoves(state, 'B', false), /Incomplete move evaluation/);
  const settled = {...state, legal_moves:[], initial:[]};
  assert.equal(evaluatedMoves(settled, 'B', true).incomplete, false);
  assert.deepEqual(evaluatedMoves(settled, 'B', false).best, []);
});

test('full book verification catches a new tied pass after the opening', () => {
  const answer = {id:'tie', first:'aa', value:'Alive'};
  const plan = {value:{result:'Alive'}, book:{'':['aa'], aa:['ab'], aaab:[]}, shortest:['aa','ab']};
  function replay(path, mode) {
    const legal_moves = [['aa'], ['ab', null], []][path.length];
    const initial = mode && legal_moves.map(m => [m ?? 'pass', plan.value]);
    return {legal_moves, initial, result:'Alive'};
  }
  checkBook(answer, plan, replay, 1);
  assert.throws(() => checkBook(answer, plan, replay, 1, true), /tie at aa/);
  plan.book.aa.push(null);
  checkBook(answer, plan, replay, 1, true);
});
