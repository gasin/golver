import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { exampleTitle, solverError } from './solver-messages.js';

const japanese = /[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}]/u;

test('every built-in example has a Japanese and an English name', () => {
  const fixtures = JSON.parse(readFileSync(new URL('../../fixtures/tsumego-spec.json', import.meta.url)));
  const examples = fixtures.filter(fixture => fixture.spec_example || fixture.sample);
  assert.ok(examples.length);
  for (const fixture of examples) {
    assert.match(exampleTitle(fixture, 'ja'), japanese, fixture.id);
    assert.doesNotMatch(exampleTitle(fixture, 'en'), japanese, fixture.id);
    assert.match(exampleTitle(fixture, 'en'), /[A-Za-z]/, fixture.id);
  }
});

test('localize both plain Wasm diagnostics and worker errors', () => {
  for (const prefix of ['', 'Error: ']) {
    assert.match(solverError(prefix + 'ページを再読み込みしてください。', 'ja'), /再読み込み/);
    assert.match(solverError(prefix + 'ページを再読み込みしてください。', 'en'), /Reload the page/);
    assert.match(solverError(prefix + 'initial block has no liberties', 'ja'), /呼吸点/);
    assert.match(solverError(prefix + 'その交点には着手できません。', 'en'), /cannot play/);
    assert.match(solverError(prefix + '交点の指定が無効です (zz)', 'en'), /Invalid point/);
  }
});

test('never display raw exceptions or unknown diagnostic text in either language', () => {
  for (const error of ['RuntimeError: unreachable', '内部エラー', '__proto__', 'constructor', null]) {
    const ja = solverError(error, 'ja');
    const en = solverError(error, 'en');
    assert.match(ja, japanese);
    assert.doesNotMatch(ja, /[a-z]/i);
    assert.match(en, /[a-z]/i);
    assert.doesNotMatch(en, japanese);
    for (const text of [ja, en]) assert.ok(!text.includes(String(error)));
  }
});
