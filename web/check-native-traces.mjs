import assert from 'node:assert/strict';
import { editorSetup } from './static-preview/setup.js';

// The native benchmark writes roles. The preview exposes the same events in stone colors.
function expectedKo(row, defender) {
  if (row.result !== 'Ko') return null;
  const attacker = defender === 'B' ? 'W' : 'B';
  const colors = { attack: attacker, defense: defender };
  const passes = { ...colors, 'omega(attack)': { repeat: [attacker, defender] },
    'omega(defense)': { repeat: [defender, attacker] } };
  const decode = (order, events) => order === '' ? [] : order.split(',').map(token => events[token]);
  return {
    pass_difference: Number.parseInt(row.ko_pass_delta, 10),
    ko_threat_difference: Number.parseInt(row.ko_threat_delta, 10),
    passes: decode(row.ko_pass_order, passes),
    ko_threats: decode(row.ko_threat_order, colors),
  };
}

export function checkNativeTraces(wasm, rows) {
  assert.ok(rows.length > 0, 'native snapshot has no trace rows (use sgf_search --compare-data)');
  for (const row of rows) {
    const label = `${row.fixture} (${row.turn}, ${row.target})`;
    const setup = editorSetup(JSON.parse(wasm.preview_sgf(row.input_sgf, undefined, false)));
    assert.equal(setup.turn, row.turn, label);
    assert.equal(setup.target, row.target, label);
    const [x, y] = [...setup.target].map(c => c.charCodeAt(0) - 97);
    const defender = setup.board[y * setup.size + x].color;
    const { sgf, result, ko, trace, search_work } = JSON.parse(wasm.preview_setup(JSON.stringify(setup), true));
    assert.equal(sgf, row.input_sgf, `${label}: normalized SGF`);
    assert.equal(result, row.result, label);
    assert.deepEqual(ko, expectedKo(row, defender), `${label}: ko resources and order`);
    for (const field of ['limit', 'evaluations', 'normal', 'pass_adjudication']) {
      assert.equal(String(search_work[field]), row[field], `${label}: ${field}`);
    }
    assert.equal(trace === null, row.result === 'Unknown', `${label}: missing or unexpected trace`);
    const path = trace?.steps.map(step => `;${step.color}[${step.point ?? ''}]`).join('') ?? '';
    assert.equal(path, row.sgf_path, `${label}: best line`);
    assert.equal(trace?.reason ?? '', row.trace_end, `${label}: trace end`);
    assert.equal(String(trace?.first_seen_at ?? ''), row.first_seen_at, `${label}: repetition index`);
    assert.equal(trace?.infinite_passes.join(',') ?? '', row.infinite_passes, `${label}: infinite pass intervals`);
  }
  console.log(`Matched ${rows.length} native and Wasm traces, ko values and evaluation counts`);
}
