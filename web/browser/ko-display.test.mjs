import { test } from 'node:test';
import assert from 'node:assert/strict';
import { describeKo, koDetails } from './ko-display.js';

const ja = text => text;
const en = (_, text) => text;

test('report approach and threat advantages separately from the defender’s perspective', () => {
  assert.deepEqual(describeKo(['7/2', '7/2'], 'B', undefined, ja),
    ['黒＋3.5手ヨセコウ', '黒 コウ材＋3.5個']);
  assert.deepEqual(describeKo(['7/2', '-7/2'], 'W', undefined, ja),
    ['白＋3.5手ヨセコウ', '黒 コウ材＋3.5個']);
  assert.deepEqual(describeKo(['-1', '1'], 'W', null, en),
    ['1-step approach ko for Black', 'White +1 ko threat']);
  assert.deepEqual(describeKo(['0', '0'], 'B', null, ja), ['互角のコウ']);
});

test('compact English scores distinguish approach ko from equivalent steps', () => {
  const ruling = {kind:'finite', attack:3, defense:3};
  assert.deepEqual(describeKo(['-3/2', '0'], 'B', ruling, en),
    ['Pass-loop ko · White +1.5 steps (equiv.)']);
  assert.deepEqual(describeKo(['1', '-1'], 'B', ruling, en),
    ['Pass-loop ko · Black +1 step (equiv.)', 'White +1 ko threat']);
  assert.deepEqual(describeKo(['3/2', '-7/2'], 'W', null, en),
    ['1.5-step approach ko for White', 'Black +3.5 ko threats']);
  assert.deepEqual(describeKo(['0', '7/2'], 'B', null, en), ['Black +3.5 ko threats']);
  assert.deepEqual(describeKo(['1/4', '0'], 'W', undefined, en),
    ['Ko · White +0.25 steps (equiv.)']);
});

test('do not infer the ending or a delay from U and a whole threat balance', () => {
  const score = ['1/4', '0'];
  const ruling = {kind:'finite', attack:1, defense:2};
  assert.deepEqual(describeKo(score, 'B', undefined, ja), ['コウ・黒＋0.25手換算']);
  assert.deepEqual(describeKo(score, 'B', ruling, ja), ['万年コウ・黒＋0.25手換算']);
  assert.deepEqual(describeKo(['3/2', '0'], 'W', ruling, ja),
    ['万年コウ・白＋1.5手換算']);
  assert.deepEqual(describeKo(['-3/2', '1'], 'B', ruling, ja),
    ['万年コウ・白＋1.5手換算', '黒 コウ材＋1個']);
  assert.deepEqual(describeKo(['0', '1'], 'B', ruling, ja), ['万年コウ・黒 コウ材＋1個']);
  assert.deepEqual(koDetails(score, ruling, ja), [
    ['評価値 (U, μk)', '(0.25, 0)'], ['パス収支 μp', '−0.5'], ['万年耐久度 ρ', '1.5'],
    ['補正後のパス収支 U', 'μp + ρ/2'], ['コウ材収支 μk', '0'],
  ]);
  assert.deepEqual(koDetails(score, undefined, en), [
    ['Value (U, μk)', '(0.25, 0)'], ['Pass balance μp', 'Unknown'],
    ['Pass-loop resistance ρ', 'Unknown'],
    ['Effective pass balance U', 'μp + ρ/2'], ['Ko threat balance μk', '0'],
  ]);
});

test('keep exact signs, fractions and zeros around the adjustment formula', () => {
  const values = (ko, ruling) => koDetails(ko, ruling, ja).map(([, value]) => value);
  assert.deepEqual(values(['0', '-1/2']), ['(0, −0.5)', '0', '0', 'μp + ρ/2', '−0.5']);
  assert.deepEqual(values(['-1', '0'], null), ['(−1, 0)', '−1', '0', 'μp + ρ/2', '0']);
  assert.deepEqual(values(['1/2', '0'], {kind:'zero', escaped:true}), ['(0.5, 0)', '0.5', '0', 'μp + ρ/2', '0']);
  assert.deepEqual(values(['1/3', '-1'], {kind:'finite', attack:1, defense:1}),
    ['(1/3, −1)', '−1/6', '1', 'μp + ρ/2', '−1']);
});

test('omit zero advantages when only one balance matters', () => {
  assert.deepEqual(describeKo(['0', '-1/2'], 'W', undefined, ja), ['黒 コウ材＋0.5個']);
  assert.deepEqual(describeKo(['3/2', '0'], 'W', null, ja), ['白＋1.5手ヨセコウ']);
  assert.deepEqual(describeKo(['0', '0'], 'W', null, en), ['Even ko']);
});

test('keep repeating fractions and large exact balances intact', () => {
  assert.deepEqual(describeKo(['-1/3', '18014398509481985/2'], 'B', undefined, ja),
    ['白＋1/3手ヨセコウ', '黒 コウ材＋9007199254740992.5個']);
});
