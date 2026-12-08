import { boardCoordinate, columnNames, editorSetup, setupSgf } from './setup.js';

let defaults = [
  {
    title: 'セキ', spec_example: 'seki', url: './examples/seki-001.sgf',
    solution: { url: './examples/seki-001.solution.json' },
    value_line: { url: './examples/seki-001.value-line.solution.json' },
    initial_values: { url: './examples/seki-001.initial-values.solution.json' },
  },
];
const storageKey = 'golver.saved-sgf.v1';
const example = document.querySelector('#example');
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
const boardHeading = document.querySelector('#board-heading');
const toggleMode = document.querySelector('#toggle-mode');
const newProblem = document.querySelector('#new-problem');
const toggleSaved = document.querySelector('#toggle-saved');
const solveNote = document.querySelector('#solve-note');
const searchCount = document.querySelector('#search-count');
const initialValues = document.querySelector('#initial-values');
const boardDescription = document.querySelector('#board-description');
const boardLegend = document.querySelector('#board-legend');
const legendTarget = document.querySelector('#legend-target');
const legendMoves = document.querySelector('#legend-moves');
const legendLast = document.querySelector('#legend-last');
const editNote = document.querySelector('#edit-note');
const turn = document.querySelector('#turn');
const problemTitle = document.querySelector('#problem-title');
const sgfInput = document.querySelector('#sgf');
const solveMode = document.querySelector('#solve-mode');
const solve = document.querySelector('#solve');
const load = document.querySelector('#load');
const save = document.querySelector('#save');
const download = document.querySelector('#download');
const result = document.querySelector('#result');
const koSummary = document.querySelector('#ko-summary');
const notice = document.querySelector('#notice');
const tracePanel = document.querySelector('#trace');
const tracePosition = document.querySelector('#trace-position');
const traceEvent = document.querySelector('#trace-event');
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
const numberFormat = new Intl.NumberFormat('ja-JP');

const outcomes = { Alive: '生き', Dead: '死に', Ko: 'コウ', Unknown: '未確定' };
const toolHelp = {
  B: '交点を選んで黒石を置きます。',
  W: '交点を選んで白石を置きます。',
  erase: '消したい石を選びます。',
  target: '生きるかを調べたい石を選びます。',
  moves: '探索で着手を許す交点を選びます。',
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

function updateExamples() {
  const specification = document.createElement('optgroup');
  specification.label = '仕様書の例題';
  const recommended = document.createElement('optgroup');
  recommended.label = 'その他のサンプル';
  for (const [index, fixture] of defaults.entries()) {
    const group = fixture.spec_example ? specification : recommended;
    group.append(new Option(fixture.title, String(index)));
  }
  const entries = savedProblems();
  toggleSaved.hidden = entries.length === 0;
  toggleSaved.setAttribute('aria-pressed', String(showSaved));
  const options = [specification, recommended].filter(group => group.children.length > 0);
  const saved = document.createElement('optgroup');
  if (showSaved && entries.length) {
    saved.label = 'このブラウザの問題';
    for (const entry of entries) saved.append(new Option(entry.title, entry.id));
    options.push(saved);
  }
  if (!selectedProblem) options.unshift(new Option('問題を選択', ''));
  else if (![...specification.children, ...recommended.children, ...saved.children].some(option => option.value === selectedProblem)) {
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

function setMode(value) {
  mode = value;
  const editing = mode === 'edit';
  workspace.dataset.mode = mode;
  reader.hidden = editing;
  library.hidden = editing;
  editor.hidden = boardTools.hidden = !editing;
  toggleMode.textContent = editing ? '盤面を閲覧' : '盤面を編集';
  if (editing && viewedMove > 0) {
    viewedMove = 0;
    updateTracePosition();
  }
  renderHeading();
  if (current) renderBoard();
  updateControls();
}

function stoneColor(value) {
  return value === 'B' ? '黒' : '白';
}

function formatKo([passMean, koMean, passOrder, koOrder]) {
  return `μ (${passMean}, ${koMean}) · β (${passOrder}, ${koOrder})`;
}

function renderResult(status, ko) {
  result.textContent = outcomes[status] ?? status ?? '';
  result.hidden = !status;
  result.dataset.outcome = status in outcomes ? status : '';
  koSummary.hidden = status !== 'Ko' || !Array.isArray(ko);
  koSummary.textContent = koSummary.hidden ? '' : formatKo(ko);
}

function hasRequestedDetails() {
  return Boolean(solveMode.value === 'initial-values' ? current?.initial : current?.trace);
}

function solveMessage() {
  if (!current) return '';
  if (!current.targets.length) return '生存対象を指定してください。';
  if (points === null) return '着手点を指定してください。';
  if (solveMode.value === 'initial-values' && current.initial?.length === 0) {
    return '初期局面で判定が確定しているため、比較する初手はありません。';
  }
  if (current.search_work && current.result && current.result !== 'Unknown' && !hasRequestedDetails()) {
    const detail = solveMode.value === 'initial-values' ? '初手ごとの値' : '手順';
    return `探索上限内で${detail}を確定できませんでした。`;
  }
  return '';
}

function updateControls() {
  const editing = mode === 'edit';
  example.disabled = toggleSaved.disabled = solveMode.disabled = busy;
  toggleMode.disabled = busy || current === null;
  newProblem.disabled = busy;
  problemTitle.disabled = sgfInput.disabled = busy;
  load.disabled = busy || !sgfInput.value.trim() || sgfInput.value.trim() === boardSgf;

  const canEdit = editing && current !== null && !busy;
  boardSize.disabled = toPlay.disabled = !canEdit;
  for (const input of tools) input.disabled = !canEdit;
  const hasTarget = Boolean(current?.targets.length);
  solve.disabled = editing || busy || !hasTarget || points === null;
  solve.textContent = current?.search_work ? '再計算' : '死活を計算';
  save.disabled = download.disabled = !canEdit || !hasTarget;
  save.textContent = savedId ? '登録した問題を更新' : 'このブラウザに登録';

  solveNote.textContent = solveMessage();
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
  current = { ...preview, targets: preview.targets ?? (preview.target ? [preview.target] : []) };
  points = preview.move_points === null ? null : new Set(preview.move_points);
  syncSgf(replaceSgf);
  boardSize.value = String(preview.size);
  toPlay.value = preview.turn;
  viewedMove = 0;
  boardFrame.hidden = false;
  renderHeading();
  renderResult(preview.result, preview.ko);
  renderSearchCount();
  renderInitialValues();
  renderBoard();
  renderTrace();
}

function renderSearchCount() {
  const work = current.search_work;
  searchCount.hidden = !work;
  if (!work) return;
  const count = numberFormat.format(work.evaluations);
  const limit = current.result === 'Unknown' || !hasRequestedDetails()
    ? `／上限 ${numberFormat.format(work.limit)}回` : '';
  searchCount.textContent = `探索 ${count}回${limit}`;
}

function renderInitialValues() {
  const moves = solveMode.value === 'initial-values' ? current.initial ?? [] : [];
  initialValues.hidden = moves.length === 0;
  initialValues.tBodies[0].replaceChildren(...moves.map(([point, value]) => {
    const row = document.createElement('tr');
    const move = document.createElement('th');
    move.scope = 'row';
    move.textContent = point === 'pass' ? 'パス' : boardCoordinate(point, current.size);
    const score = row.insertCell();
    const ko = /^Ko\(([^)]+)\)$/.exec(value)?.[1];
    score.textContent = ko ? `コウ ${formatKo(ko.split(','))}` : outcomes[value] ?? value;
    row.prepend(move);
    return row;
  }));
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
  turn.textContent = step ? `${viewedMove}手目 · ${moveLabel(step)}` : `${current.size}路盤 · ${stoneColor(current.turn)}番`;
  editNote.textContent = toolHelp[activeTool];
  const stonesByColor = { B: [], W: [] };
  const targets = new Set(step?.targets ?? current.targets);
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

    const isTarget = targets.has(name);
    const isMove = Boolean(points?.has(name));
    const coordinate = boardCoordinate(name, current.size);
    if (stone) {
      stonesByColor[stone.color].push(coordinate);
      addMark(point, 'stone ' + (stone.color === 'B' ? 'black' : 'white'));
    }
    if (isTarget) addMark(point, 'target');
    if (isMove) addMark(point, 'move-point');
    if (step?.point === name) addMark(point, 'last-move');

    if (editing) {
      point.type = 'button';
      const labels = [coordinate, stone ? `${stoneColor(stone.color)}石` : '空点'];
      if (isTarget) labels.push('生存対象');
      if (isMove) labels.push('着手点');
      point.setAttribute('aria-label', labels.join('、'));
      const marked = { moves: isMove, target: isTarget };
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
    targets.size ? `生存対象 ${[...targets].map(point => boardCoordinate(point, current.size)).join('、')}` : '',
    points?.size ? `着手点 ${[...points].map(point => boardCoordinate(point, current.size)).join('、')}` : '',
  ].filter(Boolean).join('。');
  legendTarget.hidden = targets.size === 0;
  legendMoves.hidden = !points?.size;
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
  current.targets = current.targets.filter(inBounds);
  if (points) points = new Set([...points].filter(inBounds));
  boardChanged();
}

function moveLabel(step) {
  const move = step.point ? boardCoordinate(step.point, current.size) : 'パス';
  return `${stoneColor(step.color)} ${move}${step.paid_ko ? '（コウ材）' : ''}`;
}

function displayedTrace() {
  return current?.trace;
}

function renderTrace() {
  const trace = displayedTrace();
  tracePanel.hidden = !trace;
  if (!trace) return;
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
  tracePosition.textContent = step ? `${viewedMove} / ${count}手 ${moveLabel(step)}` : `初期局面（全${count}手）`;
  const deactivations = trace.deactivations?.filter(event => event.after === viewedMove) ?? [];
  traceEvent.textContent = deactivations.map(({ resource }) =>
    `${resource === 'pass' ? 'パス資源' : 'コウ資源'}を無効化`).join('、');
  traceEvent.hidden = deactivations.length === 0;
  previous.disabled = busy || viewedMove === 0;
  next.disabled = busy || viewedMove === count;
}

function clearTrace() {
  current.trace = current.result = current.ko = current.initial = current.search_work = null;
  viewedMove = 0;
  tracePanel.hidden = true;
  renderResult();
  renderSearchCount();
  renderInitialValues();
}

function addMark(point, style) {
  const mark = document.createElement('span');
  mark.className = style;
  mark.setAttribute('aria-hidden', 'true');
  point.append(mark);
}

function requestBoard(calculate = false) {
  return requestPreview({
    setup: JSON.stringify(editorSetup(current, points)),
    calculate, solveMode: solveMode.value,
  });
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

async function loadFixture(fixture) {
  const key = { 'value-line': 'value_line', 'full-trace': 'solution', 'initial-values': 'initial_values' };
  const solution = fixture[key[solveMode.value]];
  const response = await fetch(solution?.url ?? fixture.url);
  if (!response.ok) throw new Error('例題を読み込めませんでした。');
  return solution ? response.json() : requestPreview({ sgf: await response.text() });
}

function selectExample(value) {
  if (!value || value === selectedProblem) return;
  return run(async () => {
    try {
      const fixture = /^\d+$/.test(value) ? defaults[Number(value)] : undefined;
      let preview;
      if (fixture) {
        preview = await loadFixture(fixture);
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

toggleMode.addEventListener('click', () => {
  announce('');
  setMode(mode === 'edit' ? 'view' : 'edit');
});
newProblem.addEventListener('click', () => run(() => {
  const size = 5;
  savedId = null;
  problemTitle.value = '';
  selectedProblem = 'draft';
  setTool('B');
  updateExamples();
  render({ size, board: Array(size * size).fill(null), targets: [], turn: 'B', move_points: null }, true);
}));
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
solveMode.addEventListener('change', () => run(async () => {
  if (!current) return;
  clearTrace();
  renderBoard();
  const fixture = selectedFixture();
  if (fixture) render(await loadFixture(fixture));
}));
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
  const samples = fixtures.filter(fixture => fixture.spec_example || fixture.sample);
  if (samples.length) defaults = samples;
} catch {
  // The first built-in example is available even if its index failed to load.
}
updateExamples();
if (!selectedProblem) {
  const requested = new URLSearchParams(location.search).get('example');
  const match = requested ? defaults.findIndex(fixture =>
    (fixture.spec_example ?? fixture.url.split('/').pop().replace(/\.sgf$/, '')) === requested) : -1;
  await selectExample(String(match >= 0 ? match : 0));
}
