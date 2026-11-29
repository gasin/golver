import { boardCoordinate } from './setup.js';

const status = document.querySelector('#comparison-status');
const scale = document.querySelector('#value-scale');
const detail = document.querySelector('#compare-detail');
const metrics = document.querySelector('#compare-metrics');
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
    const { result } = examples[0];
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
    const problems = document.createElement('ul');
    problems.className = 'value-problems';
    problems.setAttribute('role', 'list');
    for (const entry of examples) {
      const item = document.createElement('li');
      if (entry.reference) {
        item.className = 'neutral-reference';
        item.append(renderMetrics(entry.ko));
      } else {
        const disclosure = document.createElement('details');
        const summary = document.createElement('summary');
        const overview = document.createElement('span');
        overview.className = 'value-overview';
        const title = document.createElement('span');
        title.className = 'example-title';
        title.textContent = entry.title;
        overview.append(title);
        if (entry.ko) overview.append(renderMetrics(entry.ko));
        summary.append(overview);
        disclosure.append(summary, renderDetail(entry));
        item.append(disclosure);
      }
      problems.append(item);
    }
    tier.append(problems);
    regions.get(name).append(tier);
  }
}

function renderBoard(board, example, positions, lastMove = null) {
  const { size, target, move_points } = example;
  const moves = new Set(move_points);
  const stones = { B: [], W: [] };
  board.replaceChildren();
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
    if (name === lastMove) {
      const marker = document.createElement('span');
      marker.className = 'last-move';
      point.append(marker);
    }
    board.append(point);
  }
  board.setAttribute('aria-label', [
    `${size}路盤`, `生存対象 ${boardCoordinate(target, size)}`,
    `黒石 ${stones.B.join('、') || 'なし'}`, `白石 ${stones.W.join('、') || 'なし'}`,
    `着手点 ${[...moves].map(point => boardCoordinate(point, size)).join('、') || 'なし'}`,
    ...(lastMove ? [`直前の着手 ${boardCoordinate(lastMove, size)}`] : []),
  ].join('。'));
}

function renderSequence(cell, sequence) {
  if (!sequence.length) {
    cell.textContent = 'なし';
    return;
  }
  const list = document.createElement('span');
  list.className = 'compare-sequence';
  for (const step of sequence) {
    const item = document.createElement('span');
    if (typeof step === 'string') {
      item.textContent = colors[step];
      item.dataset.color = step;
    } else {
      item.textContent = `${step.repeat.map(color => colors[color]).join('・')} ∞`;
      item.setAttribute('role', 'img');
      item.setAttribute('aria-label', `${step.repeat.map(color => colors[color]).join('・')}の交互パスが続く無限区間`);
    }
    list.append(item);
  }
  cell.append(list);
}

function renderMetrics(ko) {
  const content = metrics.content.cloneNode(true);
  content.querySelector('[data-metric="pass-difference"]').textContent = difference.format(ko.pass_difference);
  content.querySelector('[data-metric="ko-threat-difference"]').textContent = difference.format(ko.ko_threat_difference);
  renderSequence(content.querySelector('[data-metric="passes"]'), ko.passes);
  renderSequence(content.querySelector('[data-metric="ko-threats"]'), ko.ko_threats);
  return content;
}

function renderDetail(example) {
  const { target_color: defender, turn, scene } = example;
  const content = detail.content.cloneNode(true);
  const sides = content.querySelector('.compare-sides');
  const board = content.querySelector('.compare-board');
  sides.textContent = `守り ${colors[defender]}`;
  if (!scene) {
    sides.textContent += ` ／ 初手 ${colors[turn]}`;
    renderBoard(board, example, example.board);
    return content;
  }

  content.querySelector('.compare-scene').hidden = false;
  const event = content.querySelector('.compare-event');
  const prefix = `${scene.move_number}手目 · ${colors[scene.color]}が`;
  if (scene.point === null) {
    event.textContent = `${prefix}パス`;
    renderBoard(board, example, scene.board);
    return content;
  }

  const toggle = content.querySelector('.compare-toggle');
  const move = `${prefix} ${boardCoordinate(scene.point, example.size)} でコウ取り`;
  let before = false;
  function showPosition() {
    event.textContent = `${move}（${before ? '直前' : '直後'}）`;
    toggle.textContent = before ? '直後の局面を見る' : '直前の局面を見る';
    renderBoard(board, example, before ? scene.before : scene.board, before ? null : scene.point);
  }
  toggle.hidden = false;
  toggle.addEventListener('click', () => {
    before = !before;
    showPosition();
  });
  showPosition();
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
