import { boardCoordinate } from './setup.js';

const status = document.querySelector('#comparison-status');
const layout = document.querySelector('#comparison-layout');
const scale = document.querySelector('#value-scale');
const result = document.querySelector('#comparison-result');
const detail = document.querySelector('#compare-detail');
const selectors = [document.querySelector('#example-a'), document.querySelector('#example-b')];
const details = [document.querySelector('#detail-a'), document.querySelector('#detail-b')];
const outcomes = { Dead: '死に', Ko: 'コウ', Alive: '生き' };
const colors = { B: '黒', W: '白' };
const difference = new Intl.NumberFormat('ja', { signDisplay: 'exceptZero' });

function renderScale(entries, neutral) {
  const tiers = new Map();
  for (const entry of entries) {
    if (!tiers.has(entry.rank)) tiers.set(entry.rank, []);
    tiers.get(entry.rank).push(entry);
  }
  const chips = new Map();
  for (const [rank, examples] of [...tiers].reverse()) {
    const { result, ko } = examples[0];
    const tier = document.createElement('li');
    tier.className = 'value-tier';
    tier.dataset.outcome = result;
    if (rank === neutral.rank) tier.dataset.neutral = '';
    const heading = document.createElement('strong');
    heading.textContent = result !== 'Ko' ? outcomes[result]
      : rank === neutral.rank ? '中立のコウ'
      : rank > neutral.rank ? '守り寄りのコウ' : '攻め寄りのコウ';
    tier.append(heading);
    if (ko) {
      const metrics = document.createElement('small');
      metrics.textContent = `パス差 ${difference.format(ko.pass_difference)} ／ コウ材差 ${difference.format(ko.ko_threat_difference)}`;
      tier.append(metrics);
    }
    const names = document.createElement('ul');
    for (const entry of examples) {
      const chip = document.createElement('li');
      chip.textContent = entry.reference ? '比較の基準' : entry.title;
      if (!entry.reference) chips.set(entry, chip);
      names.append(chip);
    }
    tier.append(names);
    scale.append(tier);
  }
  return chips;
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

function renderDetail(container, example) {
  const { result, target_color: defender, ko, turn } = example;
  const content = detail.content.cloneNode(true);
  const outcome = content.querySelector('.compare-outcome');
  outcome.textContent = outcomes[result];
  outcome.dataset.outcome = result;
  content.querySelector('.compare-sides').textContent = `守り ${colors[defender]} ／ 初手 ${colors[turn]}`;
  renderBoard(content.querySelector('.compare-board'), example);
  content.querySelector('.compare-metrics').hidden = !ko;
  if (ko) {
    content.querySelector('[data-metric="pass-difference"]').textContent = difference.format(ko.pass_difference);
    content.querySelector('[data-metric="ko-threat-difference"]').textContent = difference.format(ko.ko_threat_difference);
    renderSequence(content.querySelector('[data-metric="passes"]'), ko.passes);
    renderSequence(content.querySelector('[data-metric="ko-threats"]'), ko.ko_threats);
  }
  container.replaceChildren(content);
}

try {
  const response = await fetch('./examples/comparison.json');
  if (!response.ok) throw new Error('Comparison examples are unavailable');
  const entries = await response.json();
  const neutral = entries.find(entry => entry.reference);
  const examples = entries.filter(entry => !entry.reference).reverse();
  const chips = renderScale(entries, neutral);
  for (const select of selectors) {
    examples.forEach(({ title }, index) => select.add(new Option(title, String(index))));
  }
  const defaultExamples = ['ordinary_ko_model', 'two_stage_ko_reference'];
  selectors.forEach((select, index) => {
    const preferred = examples.findIndex(example => example.id === defaultExamples[index]);
    select.selectedIndex = preferred >= 0 ? preferred : index;
  });

  function renderSelection() {
    const selected = selectors.map(select => examples[Number(select.value)]);
    for (const [example, chip] of chips) {
      chip.querySelector('.selection-chip')?.remove();
      const label = selected.map((item, index) => item === example ? 'AB'[index] : '').join('');
      if (label) {
        const marker = document.createElement('span');
        marker.className = 'selection-chip';
        marker.textContent = label;
        chip.prepend(marker);
      }
    }
    selected.forEach((example, index) => renderDetail(details[index], example));
    const [a, b] = selected;
    result.textContent = a.rank === b.rank ? 'A と B はモデル上で同じ値です。'
      : `${a.rank > b.rank ? 'A' : 'B'} の方が守りに有利です。`;
  }

  selectors.forEach(select => select.addEventListener('change', renderSelection));
  renderSelection();
  status.hidden = true;
  layout.hidden = false;
} catch {
  status.textContent = '例題の比較を読み込めませんでした。ページを再読み込みしてください。';
}
