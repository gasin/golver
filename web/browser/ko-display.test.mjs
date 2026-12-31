import { test } from 'node:test';
import assert from 'node:assert/strict';
import { describeKo, describeRuling } from './ko-display.js';

const ja = text => text;
const en = (_, text) => text;

test('report approach and threat advantages separately from the defender’s perspective', () => {
  assert.deepEqual(describeKo(['7/2', '7/2'], 'B', undefined, ja),
    ['黒有利な3.5手ヨセコウ', '黒がコウ材3.5個有利']);
  assert.deepEqual(describeKo(['7/2', '-7/2'], 'W', undefined, ja),
    ['白有利な3.5手ヨセコウ', '黒がコウ材3.5個有利']);
  assert.deepEqual(describeKo(['-1', '1'], 'W', null, en),
    ['1-step approach ko favoring Black', 'White ahead by 1 ko threat']);
  assert.deepEqual(describeKo(['0', '0'], 'B', null, ja), ['互角のコウ']);
});

test('do not infer the ending or a delay from U and a whole threat balance', () => {
  const score = ['1/4', '0'];
  const ruling = {kind:'finite', attack:1, defense:2};
  assert.deepEqual(describeKo(score, 'B', undefined, ja), ['コウ・黒有利な0.25手ヨセコウ換算']);
  assert.deepEqual(describeKo(score, 'B', ruling, ja), ['万年コウ・黒有利な0.25手ヨセコウ換算']);
  assert.deepEqual(describeKo(['3/2', '0'], 'W', ruling, ja),
    ['万年コウ・白有利な1.5手ヨセコウ換算']);
  assert.deepEqual(describeKo(['-3/2', '1'], 'B', ruling, ja),
    ['万年コウ・白有利な1.5手ヨセコウ換算', '黒がコウ材1個有利']);
  assert.equal(describeRuling(ruling, 'B', ja), '耐久度1.5で黒に＋0.75手');
  assert.equal(describeRuling(ruling, 'W', en), 'Resistance 1.5 gives White +0.75 on U');
});

test('omit zero advantages when only one balance matters', () => {
  assert.deepEqual(describeKo(['0', '-1/2'], 'W', undefined, ja), ['黒がコウ材0.5個有利']);
  assert.deepEqual(describeKo(['3/2', '0'], 'W', null, ja), ['白有利な1.5手ヨセコウ']);
  assert.deepEqual(describeKo(['0', '0'], 'W', null, en), ['Even ko']);
});

test('keep repeating fractions and large exact balances intact', () => {
  assert.deepEqual(describeKo(['-1/3', '18014398509481985/2'], 'B', undefined, ja),
    ['白有利な1/3手ヨセコウ', '黒がコウ材9007199254740992.5個有利']);
});
