import { editorSetup } from './setup.js';

let defaults = [
  { title: '一手で取る', url: './examples/cap-001.sgf' },
];
const storageKey = 'golver.saved-sgf.v1';
const example = document.querySelector('#example');
const newProblem = document.querySelector('#new-problem');
const board = document.querySelector('#board');
const boardSize = document.querySelector('#board-size');
const toPlay = document.querySelector('#to-play');
const tool = document.querySelector('#tool');
const editNote = document.querySelector('#edit-note');
const turn = document.querySelector('#turn');
const problemTitle = document.querySelector('#problem-title');
const sgfInput = document.querySelector('#sgf');
const solve = document.querySelector('#solve');
const load = document.querySelector('#load');
const save = document.querySelector('#save');
const download = document.querySelector('#download');
const result = document.querySelector('#result');
const koClassification = document.querySelector('#ko-classification');
const koValues = document.querySelector('#ko-values');
const searchCount = document.querySelector('#search-count');
const notice = document.querySelector('#notice');
const tracePanel = document.querySelector('#trace');
const traceReason = document.querySelector('#trace-reason');
const tracePosition = document.querySelector('#trace-position');
const traceMoves = document.querySelector('#trace-moves');
const fixtureTable = document.querySelector('#fixture-table');
const fixtureRows = document.querySelector('#fixture-rows');
const fixtureStatus = document.querySelector('#fixture-status');
const previous = document.querySelector('#previous');
const next = document.querySelector('#next');

let current = null;
let points = null;
let savedId = null;
let busy = false;
let worker = null;
let requestId = 0;
let viewedMove = 0;
const numberFormat = new Intl.NumberFormat('ja-JP');
const resultLabels = { Alive: '生き', Dead: '死に', Ko: 'コウ', Unknown: '未確定' };

function savedProblems() {
  try {
    const data = JSON.parse(localStorage.getItem(storageKey) ?? '[]');
    return Array.isArray(data) ? data.filter(entry =>
      typeof entry?.id === 'string' && typeof entry.title === 'string' && typeof entry.sgf === 'string') : [];
  } catch {
    return [];
  }
}

function updateExamples(value) {
  const specification = document.createElement('optgroup');
  specification.label = '仕様書の例題';
  const other = document.createElement('optgroup');
  other.label = 'その他のサンプル';
  for (const [index, fixture] of defaults.entries()) {
    const label = fixture.turn ? `${fixture.title}（${fixtureLabel(fixture)}）` : fixture.title;
    const group = fixture.spec_example ? specification : other;
    group.append(new Option(label, String(index)));
  }
  const options = [specification, other].filter(group => group.children.length > 0);
  for (const entry of savedProblems()) options.push(new Option(entry.title, entry.id));
  options.push(new Option('編集中の盤面', 'draft'), new Option('貼り付けた SGF', 'paste'));
  example.replaceChildren(...options);
  example.value = value;
}

function stoneColor(value) {
  return value === 'B' ? '黒' : '白';
}

function fixtureLabel(fixture) {
  return `${stoneColor(fixture.turn)}先・対象 ${stoneColor(fixture.target_color)} ${fixture.target}`;
}

function koDetails(ko) {
  const details = document.createElement('dl');
  details.className = 'ko-details';
  details.setAttribute('aria-label', 'コウの評価');
  const labels = ['パスの長期平均', 'コウ材の長期平均', 'パスの一次補正', 'コウ材の一次補正'];
  for (const [index, label] of labels.entries()) {
    const pair = document.createElement('div');
    const term = document.createElement('dt');
    const description = document.createElement('dd');
    term.textContent = label;
    description.textContent = ko[index];
    pair.append(term, description);
    details.append(pair);
  }
  return details;
}

function renderResult(status, ko) {
  result.textContent = resultLabels[status] ?? status ?? '';
  koClassification.hidden = status !== 'Ko' || !ko;
  koValues.replaceChildren(...(koClassification.hidden ? [] : [koDetails(ko)]));
}

function renderFixtureResults(fixtures) {
  const appendText = (row, value) => { row.insertCell().textContent = value; };
  fixtureRows.replaceChildren();
  for (const [index, fixture] of fixtures.entries()) {
    const row = fixtureRows.insertRow();
    const name = document.createElement('button');
    name.type = 'button';
    name.className = 'fixture-link';
    name.textContent = fixture.title;
    name.addEventListener('click', async () => {
      if (busy) return;
      example.value = String(index);
      await selectExample(example.value);
      document.querySelector('#board-heading').scrollIntoView({ block: 'start' });
    });
    const meta = document.createElement('span');
    meta.className = 'fixture-meta muted';
    meta.textContent = fixtureLabel(fixture);
    row.insertCell().append(name, meta);
    const status = row.insertCell();
    const evaluated = fixture.solution ?? fixture;
    status.textContent = resultLabels[evaluated.result];
    if (evaluated.result === 'Ko' && evaluated.ko) status.append(koDetails(evaluated.ko));
    appendText(row, numberFormat.format(fixture.search_work.evaluations));
  }
  const limit = numberFormat.format(fixtures[0].search_work.limit);
  fixtureStatus.textContent = `このビルドでの計測値。上限 ${limit} 手。「未確定」は上限到達です。`;
  fixtureTable.hidden = false;
}

function updateControls() {
  example.disabled = busy;
  newProblem.disabled = busy;
  problemTitle.disabled = busy;
  sgfInput.disabled = busy;
  load.disabled = busy || sgfInput.value.trim() === '';
  const canUseBoard = !busy && current !== null && sgfInput.value === current.sgf;
  const canEditBoard = canUseBoard && viewedMove === 0;
  boardSize.disabled = !canEditBoard;
  toPlay.disabled = !canEditBoard;
  tool.disabled = !canEditBoard;
  const hasTarget = canUseBoard && current.targets.length > 0;
  solve.disabled = !hasTarget || points === null;
  save.disabled = !hasTarget;
  save.textContent = savedId ? '登録した問題を更新' : 'このブラウザに登録';
  download.disabled = !hasTarget;
}

function announce(message, error = false) {
  notice.textContent = message;
  notice.dataset.error = String(error);
}

function requestPreview(input) {
  const id = ++requestId;
  return new Promise((resolve, reject) => {
    const unavailable = 'ソルバを読み込めませんでした。もう一度お試しください。';
    try {
      worker ??= new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
    } catch {
      reject(new Error(unavailable));
      return;
    }

    const activeWorker = worker;
    const timeoutMs = input.calculate ? 120_000 : 30_000;
    const timeout = setTimeout(() => restart('処理が時間切れになりました。もう一度お試しください。'), timeoutMs);

    function finish(error, preview) {
      clearTimeout(timeout);
      activeWorker.removeEventListener('message', onMessage);
      activeWorker.removeEventListener('error', onError);
      if (error) reject(error);
      else resolve(preview);
    }
    function restart(message) {
      activeWorker.terminate();
      worker = null;
      finish(new Error(message));
    }
    function onMessage({ data }) {
      if (data.id === id) finish(data.error && new Error(data.error), data.preview);
    }
    function onError() { restart(unavailable); }
    activeWorker.addEventListener('message', onMessage);
    activeWorker.addEventListener('error', onError);
    try {
      activeWorker.postMessage({ id, ...input });
    } catch {
      restart(unavailable);
    }
  });
}

function render(preview) {
  current = { ...preview, targets: preview.targets ?? (preview.target ? [preview.target] : []) };
  points = preview.move_points === null ? null : new Set(preview.move_points);
  sgfInput.value = preview.sgf;
  boardSize.value = String(preview.size);
  toPlay.value = preview.turn;
  viewedMove = 0;
  renderResult(preview.result, preview.ko);
  renderSearchCount(preview.search_work, preview.result, preview.precomputed);
  renderBoard();
  renderTrace();
}

function renderSearchCount(work, status, precomputed) {
  searchCount.hidden = !work;
  searchCount.textContent = '';
  if (!work) return;
  const number = value => numberFormat.format(value);
  const count = status === 'Unknown'
    ? `${number(work.evaluations)}回／上限 ${number(work.limit)}回`
    : `${number(work.evaluations)}回`;
  searchCount.textContent = `${precomputed ? '例題の事前計算 ' : ''}探索回数 ${count}（裁定 ${number(work.rule_states)}回、無条件生の確認 ${number(work.attack_states)}回、終端証明の展開 ${number(work.board_states)}回）`;
}

function renderBoard() {
  const step = viewedMove === 0 ? null : current.trace.steps[viewedMove - 1];
  const snapshot = step ? step.board : current.board;
  const targets = new Set(step ? step.targets : current.targets);
  board.replaceChildren();
  board.style.setProperty('--size', current.size);
  turn.textContent = step ? `${viewedMove}手目 ${moveLabel(step)} の後` : (current.turn === 'B' ? '黒番' : '白番');
  editNote.textContent = step ? '編集するには初期局面に戻ります。'
    : `${targets.size ? `生存対象 ${[...targets].join('・')}` : '生存対象を指定してください'} ／ ${points ? `着手点 ${points.size} 箇所` : '着手点を指定してください'}`;
  for (const [i, stone] of snapshot.entries()) {
    const x = i % current.size;
    const y = Math.floor(i / current.size);
    const name = String.fromCharCode(97 + x, 97 + y);
    const point = document.createElement('button');
    point.type = 'button';
    point.className = 'point';
    if (x === 0) point.classList.add('edge-left');
    if (x === current.size - 1) point.classList.add('edge-right');
    if (y === 0) point.classList.add('edge-top');
    if (y === current.size - 1) point.classList.add('edge-bottom');
    point.setAttribute('aria-label', name);
    if (stone) addMark(point, 'stone ' + (stone.color === 'B' ? 'black' : 'white'));
    if (targets.has(name)) addMark(point, 'target');
    if (step) {
      point.disabled = true;
      if (name === step.point) addMark(point, 'last-move');
    } else {
      if (points?.has(name)) addMark(point, 'move-point');
      const marked = { moves: points?.has(name) ?? false, target: targets.has(name) };
      if (tool.value in marked) point.setAttribute('aria-pressed', String(marked[tool.value]));
    }
    point.addEventListener('click', () => editPoint(i, name));
    board.append(point);
  }
}

function editPoint(index, name) {
  if (tool.disabled) return;
  const stone = current.board[index];
  switch (tool.value) {
    case 'B':
    case 'W':
      if (stone?.color === tool.value) return;
      current.board[index] = { color: tool.value, fixed: false };
      current.targets = current.targets.filter(target => target !== name);
      break;
    case 'erase':
      if (!stone) return;
      current.board[index] = null;
      current.targets = current.targets.filter(target => target !== name);
      break;
    case 'target':
      if (!stone) {
        editNote.textContent = '石のある交点を選んでください。';
        return;
      }
      current.targets = current.targets.includes(name)
        ? current.targets.filter(target => target !== name) : [...current.targets, name];
      break;
    case 'moves':
      points ??= new Set();
      if (!points.delete(name)) points.add(name);
      break;
  }
  const restoreFocus = document.activeElement?.getAttribute('aria-label') === name;
  boardChanged();
  if (restoreFocus) board.children[index].focus({ preventScroll: true });
}

function boardChanged() {
  syncSgf('');
  clearTrace();
  announce('');
  renderBoard();
  updateControls();
}

function syncSgf(sgf) {
  current.sgf = sgf;
  sgfInput.value = sgf;
}

function resizeBoard(size) {
  const { size: oldSize, board: oldBoard } = current;
  const inBounds = name => name.charCodeAt(0) - 97 < size && name.charCodeAt(1) - 97 < size;
  current.board = Array.from({ length: size * size }, (_, index) => {
    const x = index % size;
    const y = Math.floor(index / size);
    return x < oldSize && y < oldSize ? oldBoard[y * oldSize + x] : null;
  });
  current.size = size;
  current.targets = current.targets.filter(inBounds);
  if (points) points = new Set([...points].filter(inBounds));
  boardChanged();
}

function moveLabel(step) {
  return `${step.color === 'B' ? '黒' : '白'} ${step.point ?? 'パス'}${step.paid_ko ? '（コウ材付き）' : ''}`;
}

function renderTrace() {
  const trace = current.trace;
  tracePanel.hidden = !trace;
  if (!trace) return;
  traceReason.textContent = trace.reason === 'board'
    ? (current.result === 'Dead' ? 'すべての対象を捕獲して確定' : '残存対象の無条件生が確定')
    : `${trace.first_seen_at === 0 ? '初期局面' : `${trace.first_seen_at}手目の局面`}と同じ探索状態に戻ったため確定`;
  const labels = ['初期局面', ...trace.steps.map((step, i) => {
    const retired = trace.deactivations.find(item => item.after === i + 1);
    const label = retired ? `（${retired.resource === 'pass' ? 'パス' : 'コウ'}資源が無効）` : '';
    return `${i + 1} ${moveLabel(step)}${label}`;
  })];
  traceMoves.replaceChildren(...labels.map((label, index) => {
    const item = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = label;
    button.addEventListener('click', () => showMove(index));
    item.append(button);
    return item;
  }));
  updateTracePosition();
}

function showMove(index) {
  if (busy || !current?.trace || index < 0 || index > current.trace.steps.length) return;
  viewedMove = index;
  renderBoard();
  updateTracePosition();
  updateControls();
}

function updateTracePosition() {
  const count = current.trace.steps.length;
  const step = viewedMove === 0 ? null : current.trace.steps[viewedMove - 1];
  tracePosition.textContent = step ? `${viewedMove} / ${count}手 ${moveLabel(step)}` : `初期局面（全${count}手）`;
  previous.disabled = viewedMove === 0;
  next.disabled = viewedMove === count;
  Array.from(traceMoves.querySelectorAll('button')).forEach((button, index) => {
    if (index === viewedMove) button.setAttribute('aria-current', 'step');
    else button.removeAttribute('aria-current');
  });
}

function clearTrace() {
  if (current?.trace) {
    current.trace = null;
    if (viewedMove > 0) {
      viewedMove = 0;
      renderBoard();
    }
  }
  tracePanel.hidden = true;
  renderResult();
  renderSearchCount();
}

function addMark(point, style) {
  const mark = document.createElement('span');
  mark.className = style;
  mark.setAttribute('aria-hidden', 'true');
  point.append(mark);
}

function requestBoard(calculate = false) {
  return requestPreview({ setup: JSON.stringify(editorSetup(current, points)), calculate });
}

async function run(operation) {
  if (busy) return;
  busy = true;
  updateControls();
  announce('');
  try { await operation(); }
  catch (error) { announce(error.message ?? String(error), true); }
  finally { busy = false; updateControls(); }
}

function selectExample(value) {
  return run(async () => {
    const builtIn = defaults[value];
    if (builtIn) {
      const response = await fetch(builtIn.solution?.url ?? builtIn.url);
      if (!response.ok) throw new Error('例題を読み込めませんでした');
      if (builtIn.solution) {
        render({ ...await response.json(), precomputed: true });
      } else {
        const preview = await requestPreview({ sgf: await response.text() });
        render({ ...preview, result: builtIn.result, ko: builtIn.ko, search_work: builtIn.search_work });
      }
      savedId = null;
      problemTitle.value = '';
      tool.value = 'moves';
    } else if (value === 'paste') {
      sgfInput.focus();
    } else if (value !== 'draft') {
      const entry = savedProblems().find(problem => problem.id === value);
      if (!entry) throw new Error('保存した問題が見つかりません');
      render(await requestPreview({ sgf: entry.sgf }));
      savedId = entry.id;
      problemTitle.value = entry.title;
      tool.value = 'moves';
    }
  });
}

newProblem.addEventListener('click', () => run(() => {
  const size = 5;
  savedId = null;
  problemTitle.value = '';
  tool.value = 'B';
  example.value = 'draft';
  render({ size, board: Array(size * size).fill(null), target: null, turn: 'B', move_points: null, sgf: '', trace: null });
}));
boardSize.addEventListener('change', () => resizeBoard(Number(boardSize.value)));
tool.addEventListener('change', renderBoard);
toPlay.addEventListener('change', () => {
  current.turn = toPlay.value;
  boardChanged();
});

example.addEventListener('change', () => selectExample(example.value));
previous.addEventListener('click', () => showMove(viewedMove - 1));
next.addEventListener('click', () => showMove(viewedMove + 1));
sgfInput.addEventListener('input', () => {
  example.value = 'paste';
  clearTrace();
  updateControls();
});
load.addEventListener('click', () => run(async () => {
  render(await requestPreview({ sgf: sgfInput.value }));
  savedId = null;
  problemTitle.value = '';
  tool.value = 'moves';
  example.value = 'paste';
}));
solve.addEventListener('click', () => run(async () => {
  renderSearchCount();
  renderResult('計算中…');
  try { render(await requestBoard(true)); }
  catch (error) { renderResult(); throw error; }
}));
save.addEventListener('click', () => run(async () => {
  const preview = await requestBoard();
  const problems = savedProblems();
  const existing = problems.find(problem => problem.id === savedId);
  const title = problemTitle.value.trim() || existing?.title || `保存した問題 ${problems.length + 1}`;
  const id = existing?.id ?? `saved-${Date.now()}`;
  if (existing) Object.assign(existing, { title, sgf: preview.sgf });
  else problems.push({ id, title, sgf: preview.sgf });
  try {
    localStorage.setItem(storageKey, JSON.stringify(problems));
  } catch {
    throw new Error('このブラウザに登録できませんでした。SGF をダウンロードして保存できます。');
  }
  savedId = id;
  syncSgf(preview.sgf);
  problemTitle.value = title;
  updateExamples(savedId);
  announce('このブラウザに登録しました。');
}));
download.addEventListener('click', () => run(async () => {
  const preview = await requestBoard();
  syncSgf(preview.sgf);
  const url = URL.createObjectURL(new Blob([preview.sgf], { type: 'application/x-go-sgf' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = 'problem.sgf';
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}));

boardSize.replaceChildren(...Array.from({ length: 19 }, (_, i) => new Option(`${i + 1} 路`, String(i + 1))));
try {
  const response = await fetch('./examples/index.json');
  if (!response.ok) throw new Error('探索結果を取得できませんでした');
  const fixtures = await response.json();
  renderFixtureResults(fixtures);
  defaults = fixtures;
} catch {
  fixtureStatus.textContent = 'フィクスチャの探索結果を読み込めませんでした。';
}
updateExamples('0');
selectExample('0');
