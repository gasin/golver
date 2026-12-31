import { test } from 'node:test';
import assert from 'node:assert/strict';
import { describeKo, passBreakdown } from './ko-display.js';

const ja = text => text;
const en = (_, text) => text;

test('report approach and threat advantages separately from the defender’s perspective', () => {
  assert.deepEqual(describeKo(['7/2', '7/2'], 'B', undefined, ja),
    ['黒有利な3.5手ヨセコウ', '黒がコウ材3.5個有利']);
  assert.deepEqual(describeKo(['7/2', '-7/2'], 'W', undefined, ja),
    ['白有利な3.5手ヨセコウ', '黒がコウ材3.5個有利']);
  assert.deepEqual(describeKo(['-1', '1'], 'W', null, en),
    ['1-step approach ko favoring Black', 'White ahead by 1 ko threat']);
  assert.deepEqual(describeKo(['0', '0'], 'B', null, ja), ['コウ（ヨセの差なし）', 'コウ材は互角']);
});

test('do not infer the ending or a delay from U and a whole threat balance', () => {
  const score = ['1/4', '0'];
  const ruling = {kind:'finite', attack:1, defense:2};
  assert.deepEqual(describeKo(score, 'B', undefined, ja), ['コウ・黒が0.25手有利（U）', 'コウ材は互角']);
  assert.deepEqual(describeKo(score, 'B', ruling, ja), ['万年コウ・黒が0.25手有利（U）', 'コウ材は互角']);
  assert.deepEqual(passBreakdown(score[0], ruling),
    {mean:'−0.5', resistance:'1.5', adjustment:'0.75', effective:'0.25'});
  assert.deepEqual(passBreakdown('-1/4', {attack:2, defense:3}),
    {mean:'−1.5', resistance:'2.5', adjustment:'1.25', effective:'−0.25'});
});

test('keep repeating fractions and large exact balances intact', () => {
  assert.deepEqual(describeKo(['-1/3', '18014398509481985/2'], 'B', undefined, ja),
    ['白有利な1/3手ヨセコウ', '黒がコウ材9007199254740992.5個有利']);
});
