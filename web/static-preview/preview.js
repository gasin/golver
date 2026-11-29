import { editorSetup, koThreatsForTrace, setupSgf } from './setup.js';

let defaults = [
  { title: '一手で取る', url: './examples/one_move_capture.sgf', preset: { order: 0 } },
];
const storageKey = 'golver.saved-sgf.v1';
const example = document.querySelector('#example');
const newProblem = document.querySelector('#new-problem');
const board = document.querySelector('#board');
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
const koValues = document.querySelector('#ko-values');
const searchCount = document.querySelector('#search-count');
const notice = document.querySelector('#notice');
const tracePanel = document.querySelector('#trace');
const traceHeading = document.querySelector('#trace-heading');
const traceReason = document.querySelector('#trace-reason');
const tracePosition = document.querySelector('#trace-position');
const resourceTotals = document.querySelector('#resource-totals');
const resourceWaits = document.querySelector('#resource-waits');
const traceMoves = document.querySelector('#trace-moves');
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

function formatConsumption(steps) {
  return steps.map(step => typeof step === 'string'
    ? stoneColor(step)
    : `（${step.repeat.map(stoneColor).join(' → ')}）∞`).join(' → ') || 'なし';
}

function koDetails(ko) {
  const details = document.createElement('dl');
  details.className = 'ko-details';
  details.setAttribute('aria-label', 'コウの種別');
  for (const [label, value] of [
    ['パス差', differenceFormat.format(ko.pass_difference)],
    ['コウ材差', differenceFormat.format(ko.ko_threat_difference)],
    ['パス順', formatConsumption(ko.passes)],
    ['コウ材順', formatConsumption(ko.ko_threats)],
  ]) {
    const pair = document.createElement('div');
    const term = document.createElement('dt');
    const description = document.createElement('dd');
    term.textContent = label;
    description.textContent = value;
    pair.append(term, description);
    details.append(pair);
  }
  return details;
}

function renderResult(status, ko) {
  result.textContent = outcomes[status] ?? status ?? '';
  result.hidden = !status;
  result.dataset.outcome = status in outcomes ? status : '';
  koClassification.hidden = status !== 'Ko' || !ko;
  koValues.replaceChildren(...(koClassification.hidden ? [] : [koDetails(ko)]));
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
  board.hidden = false;
  renderHeading();
  renderResult(preview.result, preview.ko);
  renderSearchCount(preview.search_work, preview.result);
  renderBoard();
  renderTrace();
}

function renderSearchCount(work, status) {
  searchCount.hidden = !work;
  searchCount.textContent = '';
  if (!work) return;
  const number = value => numberFormat.format(value);
  const count = status === 'Unknown'
    ? `${number(work.evaluations)}回／上限 ${number(work.limit)}回`
    : `${number(work.evaluations)}回`;
  searchCount.textContent = `探索回数 ${count}（通常 ${number(work.normal)}回、連続パス判定 ${number(work.pass_adjudication)}回）`;
}

function renderBoard() {
  const editing = mode === 'edit';
  const step = viewedMove === 0 ? null : displayedTrace().steps[viewedMove - 1];
  const snapshot = step ? step.board : current.board;
  board.replaceChildren();
  board.style.setProperty('--size', current.size);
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
    if (stone) {
      stonesByColor[stone.color].push(name);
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
      const labels = [name, stone ? `${stoneColor(stone.color)}石` : '空点'];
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
    showsTarget ? `生存対象 ${current.target}` : '',
    points?.size ? `着手点 ${[...points].join('、')}` : '',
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
  return `${stoneColor(step.color)} ${step.point ?? 'パス'}${koThreats[index] ? '（コウ材）' : ''}`;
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
  traceReason.textContent = opening
    ? '双方が待つ場合のコウを、攻めが盤上に仕掛けた手順で表示します。'
    : trace.reason === 'board'
    ? (current.result === 'Dead' ? '対象の連を捕獲して確定' : '対象の連の無条件生が確定')
    : trace.reason === 'passes' ? '連続パス後に終局を選択。攻め側の仕掛けを評価して確定'
    : `${trace.first_seen_at === 0 ? '初期局面' : `${trace.first_seen_at}手目の局面`}と同じ探索状態に戻ったため確定`;
  const labels = ['初期局面', ...trace.steps.map((step, i) => {
    const interval = trace.infinite_passes?.includes(i) ? '（ここからの2パスが無限待ちを表す）' : '';
    return `${i + 1} ${moveLabel(step, i)}${interval}`;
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
  const step = viewedMove === 0 ? null : displayedTrace().steps[viewedMove - 1];
  tracePosition.textContent = step ? `${viewedMove} / ${count}手 ${moveLabel(step, viewedMove - 1)}` : `初期局面（全${count}手）`;
  renderResources(trace);
  previous.disabled = busy || viewedMove === 0;
  next.disabled = busy || viewedMove === count;
  Array.from(traceMoves.querySelectorAll('button')).forEach((button, index) => {
    if (index === viewedMove) button.setAttribute('aria-current', 'step');
    else button.removeAttribute('aria-current');
  });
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
  current.trace = current.result = current.ko = current.search_work = null;
  viewedMove = 0;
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
  if (!value || value === selectedProblem) return;
  return run(async () => {
    try {
      const fixture = /^\d+$/.test(value) ? defaults[Number(value)] : undefined;
      let preview;
      if (fixture) {
        const response = await fetch(fixture.url);
        if (!response.ok) throw new Error('例題を読み込めませんでした。');
        preview = await requestPreview({ sgf: await response.text() });
        preview = { ...preview, result: fixture.result, ko: fixture.ko, search_work: fixture.search_work };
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
  renderSearchCount();
  renderResult('計算中…');
  solve.textContent = '計算中…';
  try { render(await requestBoard(true)); }
  catch (error) {
    renderResult(current.result, current.ko);
    renderSearchCount(current.search_work, current.result);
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
