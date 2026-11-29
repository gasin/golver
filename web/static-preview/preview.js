import { editorSetup, koThreatsForTrace, setupSgf } from './setup.js';

let defaults = [
  { title: 'アタリ', url: './examples/one_move_capture.sgf', preset: { order: 0 } },
];
const storageKey = 'golver.saved-sgf.v1';
const columnNames = 'ABCDEFGHJKLMNOPQRST';
const example = document.querySelector('#example');
const newProblem = document.querySelector('#new-problem');
const board = document.querySelector('#board');
const boardFrame = document.querySelector('#board-frame');
const boardColumns = document.querySelector('#board-columns');
const boardRows = document.querySelector('#board-rows');
const boardSize = document.querySelector('#board-size');
const toPlay = document.querySelector('#to-play');
const tools = [...document.querySelectorAll('input[name="tool"]')];
const workspace = document.querySelector('#workspace');
const reader = document.querySelector('#reader');
const editor = document.querySelector('#editor');
const library = document.querySelector('#library');
const boardTools = document.querySelector('#board-tools');
const modeHeading = document.querySelector('#mode-heading');
const boardHeading = document.querySelector('#board-heading');
const toggleMode = document.querySelector('#toggle-mode');
const toggleSaved = document.querySelector('#toggle-saved');
const solveNote = document.querySelector('#solve-note');
const boardDescription = document.querySelector('#board-description');
const boardLegend = document.querySelector('#board-legend');
const legendTarget = document.querySelector('#legend-target');
const legendMoves = document.querySelector('#legend-moves');
const legendFixed = document.querySelector('#legend-fixed');
const legendLast = document.querySelector('#legend-last');
const editNote = document.querySelector('#edit-note');
const turn = document.querySelector('#turn');
const problemTitle = document.querySelector('#problem-title');
const sgfInput = document.querySelector('#sgf');
const sgfPanel = sgfInput.closest('details');
const solve = document.querySelector('#solve');
const load = document.querySelector('#load');
const save = document.querySelector('#save');
const download = document.querySelector('#download');
const result = document.querySelector('#result');
const koClassification = document.querySelector('#ko-classification');
const koPassDifference = document.querySelector('#ko-pass-difference');
const koThreatDifference = document.querySelector('#ko-threat-difference');
const koPassOrder = document.querySelector('#ko-pass-order');
const koThreatOrder = document.querySelector('#ko-threat-order');
const notice = document.querySelector('#notice');
const tracePanel = document.querySelector('#trace');
const traceHeading = document.querySelector('#trace-heading');
const tracePosition = document.querySelector('#trace-position');
const resourceTotals = document.querySelector('#resource-totals');
const resourceWaits = document.querySelector('#resource-waits');
const previous = document.querySelector('#previous');
const next = document.querySelector('#next');

let current = null;
let boardSgf = '';
let mode = 'view';
let selectedProblem = '';
let showSaved = false;
let activeTool = 'moves';
let points = null;
let savedId = null;
let busy = false;
let worker = null;
let requestId = 0;
let viewedMove = 0;
let koThreats = [];
const numberFormat = new Intl.NumberFormat('ja-JP');
const differenceFormat = new Intl.NumberFormat('ja-JP', { signDisplay: 'exceptZero' });

const outcomes = { Alive: '生き', Dead: '死に', Ko: 'コウ', Unknown: '未確定' };
const toolHelp = {
  B: '交点を選んで黒石を置きます。',
  W: '交点を選んで白石を置きます。',
  erase: '消したい石を選びます。',
  target: '生きるかを調べたい石を1つ選びます。',
  moves: '探索で着手を許す交点を選びます。',
  fixed: '探索中に動かさない石を選びます。',
};

function savedProblems() {
  try {
    const data = JSON.parse(localStorage.getItem(storageKey) ?? '[]');
    return Array.isArray(data) ? data.filter(entry =>
      typeof entry?.id === 'string' && typeof entry.title === 'string' && typeof entry.sgf === 'string') : [];
  } catch {
    return [];
  }
}

function selectedFixture() {
  return /^\d+$/.test(selectedProblem) ? defaults[Number(selectedProblem)] : undefined;
}

function presets() {
  const entries = defaults.map((fixture, index) => ({ fixture, index }));
  return entries.filter(({ fixture }) => fixture.preset)
    .sort((a, b) => a.fixture.preset.order - b.fixture.preset.order);
}

function updateExamples() {
  const recommended = document.createElement('optgroup');
  recommended.label = '例題';
  for (const { fixture, index } of presets()) {
    recommended.append(new Option(fixture.title, String(index)));
  }
  const entries = savedProblems();
  toggleSaved.hidden = entries.length === 0;
  toggleSaved.setAttribute('aria-pressed', String(showSaved));
  const options = [recommended];
  const saved = document.createElement('optgroup');
  if (showSaved && entries.length) {
    saved.label = 'このブラウザの問題';
    for (const entry of entries) saved.append(new Option(entry.title, entry.id));
    options.push(saved);
  }
  if (!selectedProblem) options.unshift(new Option('問題を選択', ''));
  else if (![...recommended.children, ...saved.children].some(option => option.value === selectedProblem)) {
    const title = entries.find(entry => entry.id === selectedProblem)?.title ?? selectedFixture()?.title ??
      (selectedProblem === 'paste' ? '読み込んだ SGF' : '編集中の問題');
    options.unshift(new Option(title, selectedProblem));
  }

  example.replaceChildren(...options);
  example.value = selectedProblem;
}

function renderHeading() {
  const fixture = selectedFixture();
  boardHeading.textContent = problemTitle.value.trim() || fixture?.title ||
    (selectedProblem === 'paste' ? '読み込んだ SGF' : current ? '編集中の問題' : '盤面');
}

function setTool(value) {
  activeTool = value;
  for (const input of tools) input.checked = input.value === value;
}

function setMode(value, focus = false) {
  mode = value;
  const editing = mode === 'edit';
  workspace.dataset.mode = mode;
  reader.hidden = editing;
  library.hidden = newProblem.hidden = editing;
  editor.hidden = boardTools.hidden = !editing;
  if (editing) sgfPanel.open = true;
  modeHeading.textContent = editing ? '盤面を編集' : '詰碁を読む';
  toggleMode.textContent = editing ? '盤面を閲覧' : '盤面を編集';
  if (editing && viewedMove > 0) {
    viewedMove = 0;
    updateTracePosition();
  }
  renderHeading();
  if (current) renderBoard();
  updateControls();
  if (focus) modeHeading.focus();
}

function stoneColor(value) {
  return value === 'B' ? '黒' : '白';
}

function colorChip(color) {
  const chip = document.createElement('span');
  chip.className = 'ko-color';
  chip.dataset.color = color;
  chip.textContent = stoneColor(color);
  return chip;
}

function renderConsumption(target, steps, label) {
  if (!steps.length) {
    target.textContent = 'なし';
    return;
  }

  const order = document.createElement('ol');
  order.className = 'ko-sequence';
  order.setAttribute('aria-labelledby', label);
  for (const step of steps) {
    const item = document.createElement('li');
    if (typeof step === 'string') {
      item.append(colorChip(step));
    } else {
      item.className = 'ko-repeat';
      item.append(...step.repeat.map(colorChip));
      const infinity = document.createElement('span');
      infinity.setAttribute('aria-hidden', 'true');
      infinity.textContent = '∞';
      const meaning = document.createElement('span');
      meaning.className = 'sr-only';
      meaning.textContent = 'の交互パスが続く無限区間';
      item.append(infinity, meaning);
    }
    order.append(item);
  }
  target.replaceChildren(order);
}

function renderResult(status, ko) {
  result.textContent = outcomes[status] ?? status ?? '';
  result.hidden = !status;
  result.dataset.outcome = status in outcomes ? status : '';
  koClassification.hidden = status !== 'Ko' || !ko;
  if (koClassification.hidden) return;
  koPassDifference.textContent = differenceFormat.format(ko.pass_difference);
  koThreatDifference.textContent = differenceFormat.format(ko.ko_threat_difference);
  renderConsumption(koPassOrder, ko.passes, 'ko-pass-label');
  renderConsumption(koThreatOrder, ko.ko_threats, 'ko-threat-label');
}

function updateControls() {
  const editing = mode === 'edit';
  example.disabled = newProblem.disabled = toggleSaved.disabled = busy;
  toggleMode.disabled = busy || current === null;
  problemTitle.disabled = sgfInput.disabled = busy;
  load.disabled = busy || !sgfInput.value.trim() || sgfInput.value.trim() === boardSgf;

  const canEdit = editing && current !== null && !busy;
  boardSize.disabled = toPlay.disabled = !canEdit;
  for (const input of tools) input.disabled = !canEdit;
  const hasTarget = Boolean(current?.target);
  solve.disabled = editing || busy || !hasTarget || points === null;
  solve.textContent = current?.trace ? '再計算' : '死活を計算';
  save.disabled = download.disabled = !canEdit || !hasTarget;
  save.textContent = savedId ? '登録した問題を更新' : 'このブラウザに登録';

  solveNote.textContent = !current ? '問題を選ぶか、新規作成してください。'
    : !hasTarget ? '編集画面で生存対象を指定してください。'
    : points === null ? '編集画面で着手点を指定してください。'
    : !current.trace && !busy ? '計算すると最善手順を一手ずつ確認できます。'
    : '';
  solveNote.hidden = !solveNote.textContent;
  const trace = displayedTrace();
  if (trace) {
    previous.disabled = busy || viewedMove === 0;
    next.disabled = busy || viewedMove === trace.steps.length;
  }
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

function syncSgf(replace = false) {
  const previous = boardSgf;
  boardSgf = setupSgf(editorSetup(current, points));
  if (replace || sgfInput.value === previous) sgfInput.value = boardSgf;
}

function render(preview, replaceSgf = false) {
  current = preview;
  points = preview.move_points === null ? null : new Set(preview.move_points);
  syncSgf(replaceSgf);
  boardSize.value = String(preview.size);
  toPlay.value = preview.turn;
  viewedMove = 0;
  boardFrame.hidden = false;
  renderHeading();
  renderResult(preview.result, preview.ko);
  renderBoard();
  renderTrace();
}

function boardCoordinate(point, size) {
  const column = columnNames[point.charCodeAt(0) - 97];
  const row = size - (point.charCodeAt(1) - 97);
  return `${column}${row}`;
}

function renderBoardCoordinates(size) {
  if (boardColumns.childElementCount === size) return;
  boardFrame.style.setProperty('--size', size);
  boardColumns.replaceChildren();
  boardRows.replaceChildren();
  for (let index = 0; index < size; index++) {
    const column = document.createElement('span');
    column.textContent = columnNames[index];
    boardColumns.append(column);
    const row = document.createElement('span');
    row.textContent = size - index;
    boardRows.append(row);
  }
}

function renderBoard() {
  const editing = mode === 'edit';
  const step = viewedMove === 0 ? null : displayedTrace().steps[viewedMove - 1];
  const snapshot = step ? step.board : current.board;
  board.replaceChildren();
  renderBoardCoordinates(current.size);
  turn.textContent = step ? `${viewedMove}手目 · ${moveLabel(step, viewedMove - 1)}` : `${current.size}路盤 · ${stoneColor(current.turn)}番`;
  editNote.textContent = toolHelp[activeTool];
  const stonesByColor = { B: [], W: [] };
  let showsTarget = false;
  const targetIndex = current.target
    ? (current.target.charCodeAt(1) - 97) * current.size + current.target.charCodeAt(0) - 97
    : -1;
  const targetColor = current.board[targetIndex]?.color;
  for (const [i, stone] of snapshot.entries()) {
    const x = i % current.size;
    const y = Math.floor(i / current.size);
    const name = String.fromCharCode(97 + x, 97 + y);
    const point = document.createElement(editing ? 'button' : 'span');
    point.className = 'point';
    if (x === 0) point.classList.add('edge-left');
    if (x === current.size - 1) point.classList.add('edge-right');
    if (y === 0) point.classList.add('edge-top');
    if (y === current.size - 1) point.classList.add('edge-bottom');

    const isTarget = i === targetIndex && stone?.color === targetColor;
    const isMove = Boolean(points?.has(name));
    const coordinate = boardCoordinate(name, current.size);
    if (stone) {
      stonesByColor[stone.color].push(coordinate);
      addMark(point, 'stone ' + (stone.color === 'B' ? 'black' : 'white') + (stone.fixed ? ' fixed' : ''));
    }
    if (isTarget) {
      showsTarget = true;
      addMark(point, 'target');
    }
    if (isMove) addMark(point, 'move-point');
    if (step?.point === name) addMark(point, 'last-move');

    if (editing) {
      point.type = 'button';
      const labels = [coordinate, stone ? `${stoneColor(stone.color)}石` : '空点'];
      if (stone?.fixed) labels.push('固定石');
      if (isTarget) labels.push('生存対象');
      if (isMove) labels.push('着手点');
      point.setAttribute('aria-label', labels.join('、'));
      const marked = { moves: isMove, target: isTarget, fixed: stone?.fixed ?? false };
      if (activeTool in marked) point.setAttribute('aria-pressed', String(marked[activeTool]));
      point.addEventListener('click', () => editPoint(i, name));
    } else {
      point.setAttribute('aria-hidden', 'true');
    }
    board.append(point);
  }

  boardDescription.textContent = editing ? turn.textContent : [
    turn.textContent,
    `黒石 ${stonesByColor.B.join('、') || 'なし'}`,
    `白石 ${stonesByColor.W.join('、') || 'なし'}`,
    showsTarget ? `生存対象 ${boardCoordinate(current.target, current.size)}` : '',
    points?.size ? `着手点 ${[...points].map(point => boardCoordinate(point, current.size)).join('、')}` : '',
  ].filter(Boolean).join('。');
  legendTarget.hidden = !showsTarget;
  legendMoves.hidden = !points?.size;
  legendFixed.hidden = !snapshot.some(stone => stone?.fixed);
  legendLast.hidden = !step?.point;
  boardLegend.hidden = [...boardLegend.children].every(item => item.hidden);
}

function editPoint(index, name) {
  if (mode !== 'edit' || busy) return;
  const stone = current.board[index];
  switch (activeTool) {
    case 'B':
    case 'W':
      if (stone?.color === activeTool) return;
      current.board[index] = { color: activeTool, fixed: false };
      if (current.target === name) current.target = null;
      break;
    case 'erase':
      if (!stone) return;
      current.board[index] = null;
      if (current.target === name) current.target = null;
      break;
    case 'target':
    case 'fixed':
      if (!stone) {
        editNote.textContent = '石のある交点を選んでください。';
        return;
      }
      if (activeTool === 'target') current.target = name;
      else stone.fixed = !stone.fixed;
      break;
    case 'moves':
      points ??= new Set();
      if (!points.delete(name)) points.add(name);
      break;
  }
  const restoreFocus = document.activeElement === board.children[index];
  boardChanged();
  if (restoreFocus) board.children[index].focus({ preventScroll: true });
}

function boardChanged() {
  if (!savedId && selectedFixture()) {
    selectedProblem = 'draft';
    updateExamples();
  }
  clearTrace();
  syncSgf();
  announce('');
  renderHeading();
  renderBoard();
  updateControls();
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
  if (current.target && !inBounds(current.target)) current.target = null;
  if (points) points = new Set([...points].filter(inBounds));
  boardChanged();
}

function moveLabel(step, index) {
  const move = step.point ? boardCoordinate(step.point, current.size) : 'パス';
  return `${stoneColor(step.color)} ${move}${koThreats[index] ? '（コウ材）' : ''}`;
}

function displayedTrace() {
  return current?.trace?.settlement_opening ?? current?.trace;
}

function renderTrace() {
  const trace = displayedTrace();
  tracePanel.hidden = !trace;
  if (!trace) return;
  koThreats = koThreatsForTrace(current.board, trace.steps);
  const opening = current.trace.settlement_opening;
  traceHeading.textContent = opening ? '裁定の根拠手順' : '最善手順';
  updateTracePosition();
}

function showMove(index) {
  const trace = displayedTrace();
  if (busy || mode !== 'view' || !trace || index < 0 || index > trace.steps.length) return;
  viewedMove = index;
  renderBoard();
  updateTracePosition();
  updateControls();
}

function updateTracePosition() {
  const trace = displayedTrace();
  const count = trace.steps.length;
  const step = viewedMove === 0 ? null : trace.steps[viewedMove - 1];
  tracePosition.textContent = step ? `${viewedMove} / ${count}手 ${moveLabel(step, viewedMove - 1)}` : `初期局面（全${count}手）`;
  renderResources(trace);
  previous.disabled = busy || viewedMove === 0;
  next.disabled = busy || viewedMove === count;
}

function renderResources(trace) {
  const totals = { B: { passes: 0, ko: 0 }, W: { passes: 0, ko: 0 } };
  const infinite = new Set(trace.infinite_passes);
  let waits = 0;
  for (let i = 0; i < viewedMove; i++) {
    const step = trace.steps[i];
    const startsWait = infinite.has(i);
    if (startsWait) waits++;
    if (step.point === null && !startsWait && !infinite.has(i - 1)) totals[step.color].passes++;
    if (koThreats[i]) totals[step.color].ko++;
  }
  resourceTotals.replaceChildren();
  for (const color of ['B', 'W']) {
    const row = resourceTotals.insertRow();
    const label = document.createElement('th');
    label.scope = 'row';
    label.textContent = stoneColor(color);
    row.append(label);
    row.insertCell().textContent = `${numberFormat.format(totals[color].passes)} 回`;
    row.insertCell().textContent = `${numberFormat.format(totals[color].ko)} 個`;
  }
  resourceWaits.hidden = waits === 0;
  resourceWaits.textContent = waits ? `交互パスの無限区間 ${numberFormat.format(waits)} 回` : '';
}

function clearTrace() {
  current.trace = current.result = current.ko = null;
  viewedMove = 0;
  tracePanel.hidden = true;
  renderResult();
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
  if (!value || value === selectedProblem) return;
  return run(async () => {
    try {
      const fixture = /^\d+$/.test(value) ? defaults[Number(value)] : undefined;
      let preview;
      if (fixture) {
        const response = await fetch(fixture.url);
        if (!response.ok) throw new Error('例題を読み込めませんでした。');
        preview = await requestPreview({ sgf: await response.text() });
        preview = { ...preview, result: fixture.result, ko: fixture.ko };
        savedId = null;
        problemTitle.value = '';
      } else {
        const entry = savedProblems().find(problem => problem.id === value);
        if (!entry) throw new Error('保存した問題が見つかりません。');
        preview = await requestPreview({ sgf: entry.sgf });
        savedId = entry.id;
        problemTitle.value = entry.title;
      }

      selectedProblem = value;
      setTool('moves');
      updateExamples();
      render(preview, true);
    } catch (error) {
      updateExamples();
      throw error;
    }
  });
}

newProblem.addEventListener('click', () => run(() => {
  const size = 5;
  savedId = null;
  problemTitle.value = '';
  selectedProblem = 'draft';
  setTool('B');
  updateExamples();
  setMode('edit', true);
  render({ size, board: Array(size * size).fill(null), target: null, turn: 'B', move_points: null, trace: null }, true);
}));
toggleMode.addEventListener('click', () => {
  announce('');
  setMode(mode === 'edit' ? 'view' : 'edit', true);
});
boardSize.addEventListener('change', () => resizeBoard(Number(boardSize.value)));
for (const input of tools) {
  input.addEventListener('change', () => {
    activeTool = input.value;
    renderBoard();
  });
}
toPlay.addEventListener('change', () => {
  current.turn = toPlay.value;
  boardChanged();
});
problemTitle.addEventListener('input', renderHeading);
toggleSaved.addEventListener('click', () => {
  showSaved = !showSaved;
  updateExamples();
});
example.addEventListener('change', () => selectExample(example.value));
previous.addEventListener('click', () => showMove(viewedMove - 1));
next.addEventListener('click', () => showMove(viewedMove + 1));
sgfInput.addEventListener('input', updateControls);
load.addEventListener('click', () => run(async () => {
  const preview = await requestPreview({ sgf: sgfInput.value });
  savedId = null;
  problemTitle.value = '';
  selectedProblem = 'paste';
  setTool('moves');
  updateExamples();
  render(preview, true);
  boardHeading.scrollIntoView({ block: 'nearest' });
}));
solve.addEventListener('click', () => run(async () => {
  renderResult('計算中…');
  solve.textContent = '計算中…';
  try { render(await requestBoard(true)); }
  catch (error) {
    renderResult(current.result, current.ko);
    throw error;
  }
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
  savedId = selectedProblem = id;
  problemTitle.value = title;
  updateExamples();
  renderHeading();
  announce('このブラウザに登録しました。');
}));
download.addEventListener('click', () => run(async () => {
  const preview = await requestBoard();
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
  if (!Array.isArray(fixtures) || !fixtures.length) throw new Error('例題がありません。');
  defaults = fixtures;
  if (!presets().length) defaults[0].preset = { order: 0 };
} catch {
  // The first built-in example is available even if its index failed to load.
}
updateExamples();
if (!selectedProblem) await selectExample(String(presets()[0].index));
