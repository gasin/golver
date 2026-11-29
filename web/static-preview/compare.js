import { boardCoordinate } from './setup.js';

const status = document.querySelector('#comparison-status');
const scale = document.querySelector('#value-scale');
const detail = document.querySelector('#compare-detail');
const outcomes = { Dead: '死に', Ko: 'コウ', Alive: '生き' };
const colors = { B: '黒', W: '白' };
const difference = new Intl.NumberFormat('ja', { signDisplay: 'exceptZero' });

function renderScale(entries, neutral) {
  const tiers = new Map();
  for (const entry of entries) {
    if (!tiers.has(entry.rank)) tiers.set(entry.rank, []);
    tiers.get(entry.rank).push(entry);
  }
  const regions = new Map();
  for (const [rank, examples] of [...tiers].sort(([a], [b]) => b - a)) {
    const { result, ko } = examples[0];
    const name = result !== 'Ko' ? outcomes[result]
      : rank === neutral.rank ? '中立のコウ'
      : rank > neutral.rank ? '守り寄りのコウ' : '攻め寄りのコウ';
    if (!regions.has(name)) {
      const region = document.createElement('li');
      region.className = 'value-region';
      region.dataset.outcome = result;
      if (rank === neutral.rank) region.dataset.neutral = '';
      const heading = document.createElement('h2');
      heading.textContent = name;
      const rows = document.createElement('ol');
      rows.className = 'value-rows';
      rows.setAttribute('role', 'list');
      region.append(heading, rows);
      scale.append(region);
      regions.set(name, rows);
    }

    const tier = document.createElement('li');
    tier.className = 'value-tier';
    if (ko) {
      const metrics = document.createElement('p');
      metrics.className = 'value-metrics';
      metrics.textContent = `パス差 ${difference.format(ko.pass_difference)} ／ コウ材差 ${difference.format(ko.ko_threat_difference)}`;
      tier.append(metrics);
    }
    const problems = document.createElement('ul');
    problems.className = 'value-problems';
    problems.setAttribute('role', 'list');
    for (const entry of examples) {
      const item = document.createElement('li');
      if (entry.reference) {
        item.className = 'neutral-reference';
        item.textContent = '消費順なし';
      } else {
        const disclosure = document.createElement('details');
        const summary = document.createElement('summary');
        summary.textContent = entry.title;
        disclosure.append(summary, renderDetail(entry));
        item.append(disclosure);
      }
      problems.append(item);
    }
    tier.append(problems);
    regions.get(name).append(tier);
  }
}

function renderBoard(board, example) {
  const { size, target, board: positions, move_points } = example;
  const moves = new Set(move_points);
  const stones = { B: [], W: [] };
  board.style.setProperty('--size', size);
  for (const [index, stone] of positions.entries()) {
    const x = index % size;
    const y = Math.floor(index / size);
    const name = String.fromCharCode(97 + x, 97 + y);
    const point = document.createElement('span');
    point.className = 'point';
    if (x === 0) point.classList.add('edge-left');
    if (x === size - 1) point.classList.add('edge-right');
    if (y === 0) point.classList.add('edge-top');
    if (y === size - 1) point.classList.add('edge-bottom');
    if (stone) {
      const marker = document.createElement('span');
      marker.className = 'stone ' + (stone.color === 'B' ? 'black' : 'white');
      if (stone.fixed) marker.classList.add('fixed');
      point.append(marker);
      stones[stone.color].push(boardCoordinate(name, size));
    }
    if (name === target) {
      const marker = document.createElement('span');
      marker.className = 'target';
      point.append(marker);
    }
    if (moves.has(name)) {
      const marker = document.createElement('span');
      marker.className = 'move-point';
      point.append(marker);
    }
    board.append(point);
  }
  board.setAttribute('aria-label', [
    `${size}路盤`, `生存対象 ${boardCoordinate(target, size)}`,
    `黒石 ${stones.B.join('、') || 'なし'}`, `白石 ${stones.W.join('、') || 'なし'}`,
    `着手点 ${[...moves].map(point => boardCoordinate(point, size)).join('、') || 'なし'}`,
  ].join('。'));
}

function renderSequence(cell, sequence) {
  if (!sequence.length) {
    cell.textContent = 'なし';
    return;
  }
  const list = document.createElement('ol');
  list.className = 'compare-sequence';
  for (const step of sequence) {
    const item = document.createElement('li');
    if (typeof step === 'string') {
      item.textContent = colors[step];
      item.dataset.color = step;
    } else {
      item.textContent = `${step.repeat.map(color => colors[color]).join('・')} ∞`;
      item.setAttribute('aria-label', `${step.repeat.map(color => colors[color]).join('・')}の交互パスが続く無限区間`);
    }
    list.append(item);
  }
  cell.append(list);
}

function renderDetail(example) {
  const { target_color: defender, ko, turn } = example;
  const content = detail.content.cloneNode(true);
  content.querySelector('.compare-sides').textContent = `守り ${colors[defender]} ／ 初手 ${colors[turn]}`;
  renderBoard(content.querySelector('.compare-board'), example);
  content.querySelector('.compare-metrics').hidden = !ko;
  if (ko) {
    renderSequence(content.querySelector('[data-metric="passes"]'), ko.passes);
    renderSequence(content.querySelector('[data-metric="ko-threats"]'), ko.ko_threats);
  }
  return content;
}

try {
  const response = await fetch('./examples/comparison.json');
  if (!response.ok) throw new Error('Comparison examples are unavailable');
  const entries = await response.json();
  const neutral = entries.find(entry => entry.reference);
  renderScale(entries, neutral);
  status.hidden = true;
  scale.hidden = false;
} catch {
  status.textContent = '例題の比較を読み込めませんでした。ページを再読み込みしてください。';
}
