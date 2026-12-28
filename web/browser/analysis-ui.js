import { t } from './i18n.js';
import { boardCoordinate, columnNames } from './setup.js';

export function bindNotice(notice) {
  let timer;
  return (message, error = false) => {
    clearTimeout(timer);
    notice.dataset.error = String(error);
    notice.textContent = message;
    if (message) {
      timer = setTimeout(() => { notice.textContent = ''; }, error ? 5000 : 2000);
    }
  };
}

export function outcome(status) {
  if (!status) return '';
  switch (status) {
    case 'Alive': return t('生き', 'Alive');
    case 'Dead': return t('死に', 'Dead');
    case 'Ko': return t('コウ', 'Ko');
    case 'Analyzing': return t('計算中…', 'Analyzing…');
    default: return t('未確定', 'Unresolved');
  }
}

export function evaluationName(value) {
  return { best: t('最善手', 'Best move'), loss: t('負ける手', 'Losing move'), ko: t('コウ', 'Ko') }[value];
}

export function settledMessage() {
  return t('この局面で判定が確定しているため、比較する初手はありません。', 'This position is settled. There are no first moves to compare.');
}

export function renderTurn(turn, color, moves, settled) {
  turn.textContent = settled ? t('終端', 'Settled') : t(`${stoneColor(color)}番`, `${stoneColor(color)} to play`);
  if (moves.length) {
    const prefix = document.createElement('span');
    prefix.className = 'turn-context';
    const variation = document.createElement('span');
    variation.className = 'variation';
    variation.textContent = t('試し打ち ', 'Variation, ');
    prefix.append(variation, t(`${moves.length}手`, `move ${moves.length}`));
    if (moves.at(-1) === null) prefix.append(t(' パス', ' pass'));
    prefix.append(' · ');
    turn.prepend(prefix);
  }
  turn.dataset.color = settled ? '' : color;
  turn.dataset.moves = String(moves.length);
}

export function stoneColor(value) {
  return value === 'B' ? t('黒', 'Black') : t('白', 'White');
}

function koFields([passMean, koMean, rho, passOrder, koOrder]) {
  return [`(${passMean}, ${koMean})`, rho, `(${passOrder}, ${koOrder})`];
}

export function renderKoTable(table, ko) {
  table.hidden = !ko;
  const fields = ko ? koFields(ko) : [];
  for (const cell of table.tBodies[0].rows[0].cells) {
    cell.textContent = fields[cell.cellIndex]?.replaceAll('-', '−') ?? '';
  }
}

// Display only certified results from the played prefix. A positive ρ in an
// initial move evaluation does not imply that the user reached a pass loop.
export function renderRuling(container, ruling, rho) {
  container.hidden = !ruling;
  container.replaceChildren();
  if (!ruling) return;
  const rows = document.createElement('dl');
  function row(label, value) {
    const key = document.createElement('dt');
    const entry = document.createElement('dd');
    key.textContent = label;
    entry.textContent = value;
    rows.append(key, entry);
  }
  const attack = t('攻め番からの δ', 'Attacker to move · δ');
  const defense = t('守り番からの δ', 'Defender to move · δ');
  const explanation = document.createElement('p');
  if (ruling.kind === 'infinite') {
    row(defense, '∞');
    explanation.textContent = t('守り番からなら、攻め側がいくらコウ材を使っても取り切れません。',
      'With the defender to move, even unlimited attacking ko threats cannot force capture.');
  } else if (ruling.kind === 'zero') {
    row(attack, 0);
    row(defense, 0);
    row(t('守り側の脱出', 'Defender can escape'), ruling.escaped ? t('可能', 'Yes') : t('不可', 'No'));
    explanation.textContent = ruling.escaped
      ? t('守り側が十分な期間コウ材を使えれば、無条件に取られる局面から脱出できます。',
        'The defender can escape unconditional capture if the ko threats last long enough.')
      : t('守り側のコウ材がいずれ尽きるなら、攻め側はコウ材なしで取れます。',
        'The attacker can force capture without using ko threats as long as the defender’s threats eventually run out.');
  } else {
    row(attack, ruling.attack);
    row(defense, ruling.defense);
    row(t('抵抗力 ρ', 'Resistance ρ'), `(${ruling.attack} + ${ruling.defense}) / 2 = ${rho}`);
    explanation.textContent = t('攻め側だけがコウ材を使えます。コウ材なしで取れれば δ = 0。必要なら、最初に使うまでの守り側のパス数に 1 を足します。',
      'Only the attacker may use ko threats. δ is 0 for capture without them. Otherwise it counts defensive passes before the first attacking threat, plus one.');
  }
  container.append(rows, explanation);
}

export function renderResult(status) {
  const result = document.getElementById('result');
  document.getElementById('result-status').hidden = !status;
  result.textContent = outcome(status);
  result.hidden = !status;
  result.dataset.outcome = ['Alive','Dead','Ko','Unknown'].includes(status) ? status : '';
}

export function renderValues(size, moves, evaluations, settledKo, ruling) {
  const loop = document.getElementById('pass-loop');
  loop.hidden = !ruling;
  if (!ruling) loop.querySelector('details').open = false;
  renderRuling(loop.querySelector('.ruling'), ruling, settledKo?.[2]);
  renderKoTable(document.getElementById('settled-ko'), settledKo);
  const initialValues = document.getElementById('initial-values');
  initialValues.hidden = !moves.length;
  initialValues.tBodies[0].replaceChildren(...moves.map(([point, value]) => {
    const row = document.createElement('tr');
    const evaluation = evaluations.get(point);
    if (evaluation) row.dataset.evaluation = evaluation;
    const move = document.createElement('th');
    move.scope = 'row';
    move.textContent = point === 'pass' ? t('パス', 'Pass') : boardCoordinate(point, size);
    const score = row.insertCell();
    const ko = /^Ko\(([^)]+)\)$/.exec(value)?.[1];
    if (ko) {
      score.append(t('コウ ', 'Ko '));
      for (const [i, field] of koFields(ko.split(',')).entries()) {
        const part = document.createElement('span');
        part.textContent = ['μ ', ' · ρ ', ' · β '][i] + field;
        score.append(part);
      }
    } else {
      score.textContent = outcome(value);
    }
    row.prepend(move);
    return row;
  }));
}

// Keep the stroke close to one CSS pixel, even at fractional display scales.
function syncGridStroke() {
  const ratio = window.devicePixelRatio || 1;
  const pixels = Math.max(1, Math.round(ratio));
  document.getElementById('board-grid').setAttribute('stroke-width', pixels / ratio);
  matchMedia(`(resolution: ${ratio}dppx)`).addEventListener('change', syncGridStroke, { once: true });
}

export function renderBoardCoordinates(size, span = size, rows = span) {
  const boardFrame = document.getElementById('board-frame');
  const boardColumns = document.getElementById('board-columns');
  const boardRows = document.getElementById('board-rows');
  if (boardColumns.childElementCount === span && boardRows.childElementCount === rows && boardFrame.dataset.size === String(size)) return;
  const grid = document.getElementById('board-grid');
  if (!grid.hasAttribute('viewBox')) syncGridStroke();
  // One SVG unit per cell. Only a cropped corner continues past the last stone.
  grid.setAttribute('viewBox', `0 0 ${span} ${rows}`);
  const right = span === size ? span - 0.5 : span;
  const bottom = rows === size ? rows - 0.5 : rows;
  const lines = [];
  boardFrame.dataset.size = String(size);
  boardFrame.style.setProperty('--size', span);
  boardFrame.style.setProperty('--rows', rows);
  boardColumns.replaceChildren();
  boardRows.replaceChildren();
  for (let index = 0; index < span; index++) {
    const center = index + 0.5;
    if (size > 1) lines.push(`M${center} 0.5V${bottom}`);
    const column = document.createElement('span');
    column.textContent = columnNames[index];
    boardColumns.append(column);
  }
  for (let index = 0; index < rows; index++) {
    if (size > 1) lines.push(`M0.5 ${index + 0.5}H${right}`);
    const row = document.createElement('span');
    row.textContent = size - index;
    boardRows.append(row);
  }
  grid.querySelector('path').setAttribute('d', lines.join(' '));
}

export function addMark(point, style) {
  const mark = document.createElement('span');
  mark.className = style;
  mark.setAttribute('aria-hidden', 'true');
  point.append(mark);
  return mark;
}

export function markMove(point, evaluation) {
  addMark(point, 'move-evaluation').dataset.evaluation = evaluation;
  point.title = evaluationName(evaluation);
}

export function markPass(button, evaluation, answer = false) {
  button.classList.toggle('answer', answer);
  if (evaluation) button.dataset.evaluation = evaluation;
  else delete button.dataset.evaluation;
  const labels = [t('パス', 'Pass')];
  if (answer) labels.push(t('答え', 'Answer'));
  if (evaluation) labels.push(evaluationName(evaluation));
  button.setAttribute('aria-label', labels.join(t('、', ', ')));
}

// The same table stays live while the mobile dialog is open.
export function bindAnalysisDetails() {
  const panel = document.querySelector('#mobile-panel');
  document.querySelector('#toggle-details').onclick = () => {
    const parts = ['#analysis-details', '#solve-note'].map(selector => {
      const node = document.querySelector(selector);
      const slot = document.createComment(selector);
      node.replaceWith(slot);
      panel.append(node);
      return { node, slot };
    });
    panel.onclose = () => {
      for (const { node, slot } of parts) slot.replaceWith(node);
    };
    panel.showModal();
  };
  matchMedia('(max-width: 47.99rem)').addEventListener('change', () => panel.close());
}
