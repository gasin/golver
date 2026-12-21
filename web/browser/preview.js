import { exampleTitle, language, solverError, t } from './i18n.js';
import {
  calculateInitialValues as readInitialValues, initialValueText, orderedInitialValues,
} from './initial-values.js';
import { boardCoordinate, columnNames, connectedPoints, editorSetup, sgfPoint } from './setup.js';

let defaults = [
  {
    title: 'セキ', spec_example: 'seki', url: './examples/seki-001.sgf',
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
const editActions = document.querySelector('#edit-actions');
const library = document.querySelector('#library');
const boardTools = document.querySelector('#board-tools');
const boardOptions = document.querySelector('#board-options');
const boardHeading = document.querySelector('#board-heading');
const toggleMode = document.querySelector('#toggle-mode');
const newProblem = document.querySelector('#new-problem');
const solveNote = document.querySelector('#solve-note');
const searchCount = document.querySelector('#search-count');
const initialValues = document.querySelector('#initial-values');
const boardDescription = document.querySelector('#board-description');
const editNote = document.querySelector('#edit-note');
const turn = document.querySelector('#turn');
const problemTitle = document.querySelector('#problem-title');
const solveSettings = document.querySelector('#solve-settings');
const toggleSolveSettings = document.querySelector('#toggle-solve-settings');
const memoryLimit = document.querySelector('#memory-limit');
const save = document.querySelector('#save');
const result = document.querySelector('#result');
const koSummary = document.querySelector('#ko-summary');
const notice = document.querySelector('#notice');
const continuationControls = document.querySelector('#continuation-controls');
const playPass = document.querySelector('#play-pass');
const undoPlay = document.querySelector('#undo-play');
const resetPlays = document.querySelector('#reset-plays');

let current = null;
let titleFromExample = null;
let mode = 'view';
let selectedProblem = '';
let activeTool = 'moves';
let points = null;
let savedId = null;
let busy = false;
let boardWorker = null;
let activeCalculation = null;
let requestId = 0;
let branchBase = null;
let branchMoves = [];
let numberFormat, outcomes, evaluationLabels, toolHelp;
function updateLabels() {
  numberFormat = new Intl.NumberFormat(language);

  outcomes = { Alive: t('生き', 'Alive'), Dead: t('死に', 'Dead'), Ko: t('コウ', 'Ko'), Unknown: t('未確定', 'Unresolved') };
  evaluationLabels = { best: t('最善手', 'Best move'), loss: t('不利な生き・死に', 'Losing move'), ko: t('コウ', 'Ko') };
  toolHelp = {
    B: t('黒石を置きます。黒石を押すと消えます。', 'Place black stones. Select a black stone again to remove it.'),
    W: t('白石を置きます。白石を押すと消えます。', 'Place white stones. Select a white stone again to remove it.'),
    erase: t('消したい石を選びます。', 'Select a stone to remove it.'),
    target: t('生存対象の石を一つ選びます。', 'Select one stone in the group whose life or death you want to check.'),
    moves: t('着手領域を指定します。空点の領域や石の連をまとめて選べます。', 'Mark the area where moves are allowed. Select a connected empty region or a chain of stones at once.'),
  };
}
updateLabels();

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
  specification.label = t('仕様書の例題', 'Specification examples');
  const recommended = document.createElement('optgroup');
  recommended.label = t('その他のサンプル', 'More examples');
  for (const [index, fixture] of defaults.entries()) {
    const group = fixture.spec_example ? specification : recommended;
    group.append(new Option(exampleTitle(fixture), String(index)));
  }
  const saved = document.createElement('optgroup');
  saved.label = t('このブラウザの問題', 'Saved on this browser');
  for (const entry of savedProblems()) saved.append(new Option(entry.title, entry.id));
  const options = [specification, recommended, saved].filter(group => group.children.length > 0);
  if (!selectedProblem) options.unshift(new Option(t('問題を選択', 'Choose a problem'), ''));
  else if (![...specification.children, ...recommended.children, ...saved.children].some(option => option.value === selectedProblem)) {
    options.unshift(new Option(t('編集中の問題', 'Draft'), selectedProblem));
  }

  example.replaceChildren(...options);
  example.value = selectedProblem;
}

function renderHeading() {
  const fixture = selectedFixture();
  boardHeading.textContent = problemTitle.value.trim() || exampleTitle(fixture) ||
    (current ? t('編集中の問題', 'Draft') : t('盤面', 'Board'));
}

function setTool(value) {
  activeTool = value;
  for (const input of tools) input.checked = input.value === value;
}

function setMode(value) {
  mode = value;
  const editing = mode === 'edit';
  if (editing) {
    stopCalculation();
    if (branchBase) render(branchBase);
    clearReaderSpace();
  }
  if (editing && !problemTitle.value) {
    titleFromExample = selectedFixture();
    problemTitle.value = exampleTitle(titleFromExample);
  }
  workspace.dataset.mode = mode;
  reader.hidden = editing;
  library.hidden = editing;
  turn.hidden = editing;
  editActions.hidden = boardTools.hidden = boardOptions.hidden = problemTitle.hidden = !editing;
  boardHeading.classList.toggle('sr-only', editing);
  renderHeading();
  if (current) renderBoard();
  updateControls();
  if (!editing) calculateInitialValues();
}

function stoneColor(value) {
  return value === 'B' ? t('黒', 'Black') : t('白', 'White');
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

function solveMessage() {
  if (!current) return '';
  if (!current.targets.length && !branchBase) return t('生存対象を指定してください。', 'Select a target stone.');
  if (points === null) return t('着手点を指定してください。', 'Select the playing area.');
  if (current.initial?.length === 0) {
    return t('この局面で判定が確定しているため、比較する初手はありません。', 'This position is settled. There are no first moves to compare.');
  }
  if (current.search_work?.memory_limited) {
    const limit = current.search_work.memory_limit_mib;
    const missing = current.result === 'Unknown' ? t('結果', 'the outcome') : t('初手ごとの値', 'all first-move outcomes');
    return t(`メモリ予算（${limit} MiB）内で${missing}を確定できませんでした。`, `Could not determine ${missing} within ${limit} MiB.`);
  }
  if (current.search_work && current.result && current.result !== 'Unknown' && !current.initial) {
    return t('探索上限内で初手ごとの値を確定できませんでした。', 'The search limit was reached before all first moves could be evaluated.');
  }
  return '';
}

function canPlay() {
  return mode === 'view' && points !== null && current?.targets.length > 0
    && current.legal_moves?.length !== 0 && current.initial?.length !== 0;
}

function updateControls() {
  const editing = mode === 'edit';
  example.disabled = toggleSolveSettings.disabled = memoryLimit.disabled = busy;
  toggleMode.textContent = editing ? t('盤面を閲覧', 'Analyze') : t('盤面を編集', 'Edit board');
  toggleMode.disabled = busy || current === null;
  newProblem.disabled = busy;
  problemTitle.disabled = busy;

  const canEdit = editing && current !== null && !busy;
  boardSize.disabled = toPlay.disabled = !canEdit;
  for (const input of tools) input.disabled = !canEdit;
  const hasTarget = Boolean(current?.targets.length);
  playPass.hidden = editing || !current || points === null;
  playPass.disabled = busy || !canPlay() || (current?.legal_moves && !current.legal_moves.includes(null));
  continuationControls.hidden = playPass.hidden;
  undoPlay.disabled = resetPlays.disabled = busy || !branchBase;
  save.disabled = !canEdit || !hasTarget;
  save.textContent = savedId ? t('登録した問題を更新', 'Update problem') : t('登録', 'Save');

  solveNote.textContent = solveMessage();
  solveNote.hidden = !solveNote.textContent;
}

function announce(message, error = false) {
  notice.textContent = message;
  notice.dataset.error = String(error);
}

function createWorker() {
  return new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
}

function releaseWorker(worker) {
  worker.terminate();
  if (worker === boardWorker) boardWorker = null;
}

function startBoardWorker() {
  const worker = createWorker();
  worker.addEventListener('error', () => {
    if (worker === boardWorker) releaseWorker(worker);
  }, { once: true });
  return worker;
}

function warmBoardWorker(memoryLimit) {
  if (boardWorker) return;
  try {
    boardWorker = startBoardWorker();
    boardWorker.postMessage({ warmup: true, memoryLimit });
  } catch {
    if (boardWorker) releaseWorker(boardWorker);
  }
}

function requestPreview(input, signal, timeLimit = Infinity, onProgress) {
  if (signal?.aborted) return Promise.reject(signal.reason);
  const id = ++requestId;
  const limit = Number(memoryLimit.value);
  return new Promise((resolve, reject) => {
    const unavailable = t('ソルバを読み込めませんでした。もう一度お試しください。', 'Could not load the solver. Please try again.');
    let activeWorker;
    try {
      activeWorker = input.calculate ? createWorker() : (boardWorker ??= startBoardWorker());
    } catch {
      reject(new Error(unavailable));
      return;
    }

    const timeoutMs = Math.min(timeLimit, input.calculate ? 120_000 : 30_000);
    const timeout = setTimeout(() => restart(t('処理が時間切れになりました。もう一度お試しください。', 'The request timed out. Please try again.')), timeoutMs);

    function finish(error, preview) {
      clearTimeout(timeout);
      signal?.removeEventListener('abort', onAbort);
      activeWorker.removeEventListener('message', onMessage);
      activeWorker.removeEventListener('error', onError);
      if (error) reject(error);
      else resolve(preview);
    }
    function restart(message) {
      releaseWorker(activeWorker);
      finish(new Error(message));
    }
    function onMessage({ data }) {
      if (data.id !== id) return;
      if (data.initialValue) {
        onProgress?.(data.initialValue);
        return;
      }
      if (input.calculate || data.memoryLimit !== undefined) releaseWorker(activeWorker);
      if (data.memoryLimit !== undefined && input.calculate) {
        finish(null, {
          ...current, move_points: [...points], initial: null,
          result: input.solveMode === 'value' ? 'Unknown' : (current.result ?? 'Unknown'),
          search_work: { memory_limited: true, memory_limit_mib: data.memoryLimit },
        });
        return;
      }
      finish(data.error && new Error(solverError(data.error)), data.preview);
    }
    function onError() { restart(unavailable); }
    function onAbort() {
      releaseWorker(activeWorker);
      finish(signal.reason);
    }
    signal?.addEventListener('abort', onAbort, { once: true });
    activeWorker.addEventListener('message', onMessage);
    activeWorker.addEventListener('error', onError);
    try {
      activeWorker.postMessage({ id, ...input, memoryLimit: limit });
      if (input.calculate) warmBoardWorker(limit);
    } catch {
      restart(unavailable);
    }
  });
}

// When the result table shrinks mid-search, keep enough space below the
// board that the browser cannot clamp the current scroll position.
function reserveReaderSpace() {
  const remaining = document.documentElement.scrollHeight - window.scrollY - window.innerHeight;
  const height = reader.getBoundingClientRect().height;
  reader.style.minHeight = window.scrollY > 0 ? `${Math.max(0, height - remaining)}px` : '';
}

function clearReaderSpace() {
  reader.style.minHeight = '';
}

window.addEventListener('resize', clearReaderSpace);
window.addEventListener('scroll', () => {
  if (window.scrollY === 0) clearReaderSpace();
});

function render(preview, continuation = false) {
  if (continuation || preview === branchBase) reserveReaderSpace();
  else clearReaderSpace();
  stopCalculation();
  if (!continuation) {
    branchBase = null;
    branchMoves = [];
  }
  current = { ...preview, targets: preview.targets ?? (preview.target ? [preview.target] : []) };
  points = preview.move_points === null ? null : new Set(preview.move_points);
  boardSize.value = String(preview.size);
  toPlay.value = preview.turn;
  boardFrame.hidden = false;
  renderHeading();
  renderResult(preview.result, preview.ko);
  renderSearchCount();
  renderInitialValues();
  renderBoard();
  updateControls();
  calculateInitialValues();
}

function renderSearchCount() {
  const work = current.search_work;
  searchCount.hidden = work?.evaluations == null;
  if (searchCount.hidden) return;
  const count = numberFormat.format(work.evaluations);
  const limit = work.memory_limit_mib === undefined
    && (current.result === 'Unknown' || !current.initial)
    ? t(`／上限 ${numberFormat.format(work.limit)}回`, ` / ${numberFormat.format(work.limit)}`) : '';
  searchCount.textContent = t(`探索 ${count}回${limit}`, `Evaluations ${count}${limit}`);
}

function displayedInitialValues(preview) {
  return preview.initial ?? orderedInitialValues(preview.initial_progress ?? [], defending(preview));
}

function renderInitialValues() {
  const moves = displayedInitialValues(current);
  initialValues.hidden = moves.length === 0;
  const evaluations = moveEvaluations(current, moves);
  initialValues.tBodies[0].replaceChildren(...moves.map(([point, value]) => {
    const row = document.createElement('tr');
    const evaluation = evaluations.get(point);
    if (evaluation) row.dataset.evaluation = evaluation;
    const move = document.createElement('th');
    move.scope = 'row';
    move.textContent = point === 'pass' ? t('パス', 'Pass') : boardCoordinate(point, current.size);
    const score = row.insertCell();
    const ko = /^Ko\(([^)]+)\)$/.exec(value)?.[1];
    score.textContent = ko ? `${t('コウ', 'Ko')} ${formatKo(ko.split(','))}` : outcomes[value] ?? value;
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

function boardIndex(point, size) {
  return (point.charCodeAt(1) - 97) * size + point.charCodeAt(0) - 97;
}

function defending(preview) {
  const target = preview.targets[0];
  return target && preview.board[boardIndex(target, preview.size)]?.color === preview.turn;
}

function moveEvaluation(preview, value) {
  const defense = defending(preview);
  const loss = defense ? 'Dead' : 'Alive';
  if (value === loss) return 'loss';
  // With incomplete analysis only a win can already be called a best move.
  const best = preview.initial == null ? (defense ? 'Alive' : 'Dead')
    : preview.result === 'Ko' && preview.ko ? `Ko(${preview.ko.join(',')})` : preview.result;
  if (value === best) return 'best';
  if (value.startsWith('Ko(')) return 'ko';
}

function moveEvaluations(preview, moves = displayedInitialValues(preview)) {
  const evaluations = new Map();
  for (const [point, value] of moves) {
    const evaluation = moveEvaluation(preview, value);
    if (evaluation) evaluations.set(point, evaluation);
  }
  return evaluations;
}

function markMove(point, evaluation) {
  addMark(point, 'move-evaluation').dataset.evaluation = evaluation;
  point.title = evaluationLabels[evaluation];
}

function markPass(evaluation) {
  if (evaluation) playPass.dataset.evaluation = evaluation;
  else delete playPass.dataset.evaluation;
  playPass.setAttribute('aria-label', evaluation ? `${t("パス、", "Pass, ")}${evaluationLabels[evaluation]}` : t('パス', 'Pass'));
}

function showInitialValue(entry) {
  const [move, value] = entry;
  current.initial_progress ??= [];
  if (current.initial_progress.some(([point]) => point === move)) return;
  current.initial_progress = [...current.initial_progress, entry];
  renderInitialValues();
  const evaluation = moveEvaluation(current, initialValueText(value));
  if (move === 'pass') {
    markPass(evaluation);
    return;
  }
  const point = board.children[boardIndex(move, current.size)];
  if (!point || !evaluation) return;
  markMove(point, evaluation);
  if (point.hasAttribute('aria-label')) {
    point.setAttribute('aria-label', `${point.getAttribute('aria-label')}${t('、', ', ')}${evaluationLabels[evaluation]}`);
  }
}

function renderBoard() {
  const editing = mode === 'edit';
  board.replaceChildren();
  renderBoardCoordinates(current.size);
  const lastMove = branchMoves.at(-1);
  const turnLabel = current.legal_moves?.length === 0 ? t('終端', 'Settled') : t(`${stoneColor(current.turn)}番`, `${stoneColor(current.turn)} to play`);
  const context = branchBase
    ? t(`試し打ち ${branchMoves.length}手`, `Variation, move ${branchMoves.length}`)
    : t(`${current.size}路盤`, `${current.size}×${current.size}`);
  turn.textContent = `${context} · ${turnLabel}`;
  editNote.textContent = toolHelp[activeTool];
  const stonesByColor = { B: [], W: [] };
  const targets = new Set(current.targets);
  const playable = canPlay();
  const legal = current.legal_moves
    ? new Set(current.legal_moves)
    : current.initial && new Set(current.initial.map(([move]) => move));
  const evaluations = editing ? new Map() : moveEvaluations(current);
  for (const [i, stone] of current.board.entries()) {
    const x = i % current.size;
    const y = Math.floor(i / current.size);
    const name = sgfPoint(i, current.size);
    const play = playable && !stone && (legal ? legal.has(name) : points.has(name));
    const point = document.createElement(editing || play ? 'button' : 'span');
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
    if (lastMove === name) addMark(point, 'last-move');
    const evaluation = evaluations.get(name);
    if (evaluation) markMove(point, evaluation);

    if (editing) {
      point.type = 'button';
      const labels = [coordinate, stone ? t(`${stoneColor(stone.color)}石`, `${stoneColor(stone.color)} stone`) : t('空点', 'Empty')];
      if (isTarget) labels.push(t('生存対象', 'Target'));
      if (isMove) labels.push(t('着手点', 'Allowed point'));
      point.setAttribute('aria-label', labels.join(t('、', ', ')));
      const marked = { moves: isMove, target: isTarget };
      if (activeTool in marked) point.setAttribute('aria-pressed', String(marked[activeTool]));
      point.addEventListener('click', () => editPoint(i, name));
    } else if (play) {
      point.type = 'button';
      const move = t(`${coordinate}に${stoneColor(current.turn)}を打つ`, `Play ${stoneColor(current.turn)} at ${coordinate}`);
      point.setAttribute('aria-label', evaluation ? `${move}${t('、', ', ')}${evaluationLabels[evaluation]}` : move);
      point.addEventListener('click', () => tryMove(name));
    } else {
      point.setAttribute('aria-hidden', 'true');
    }
    board.append(point);
  }

  boardDescription.textContent = editing ? turn.textContent : [
    turn.textContent,
    `${t('黒石', 'Black stones')} ${stonesByColor.B.join(t('、', ', ')) || t('なし', 'None')}`,
    `${t('白石', 'White stones')} ${stonesByColor.W.join(t('、', ', ')) || t('なし', 'None')}`,
    targets.size ? `${t('生存対象', 'Target')} ${[...targets].map(point => boardCoordinate(point, current.size)).join(t('、', ', '))}` : '',
    points?.size ? `${t('着手点', 'Allowed points')} ${[...points].map(point => boardCoordinate(point, current.size)).join(t('、', ', '))}` : '',
  ].filter(Boolean).join(t('。', '. '));
  markPass(evaluations.get('pass'));
}

function editPoint(index, name) {
  if (mode !== 'edit' || busy) return;
  const stone = current.board[index];
  switch (activeTool) {
    case 'B':
    case 'W':
      current.board[index] = stone?.color === activeTool ? null : { color: activeTool, fixed: false };
      current.targets = current.targets.filter(target => target !== name);
      break;
    case 'erase':
      if (!stone) return;
      current.board[index] = null;
      current.targets = current.targets.filter(target => target !== name);
      break;
    case 'target':
      if (!stone) {
        editNote.textContent = t('石のある交点を選んでください。', 'Select a point occupied by a stone.');
        return;
      }
      current.targets = current.targets.length === 1 && current.targets[0] === name ? [] : [name];
      break;
    case 'moves': {
      const group = connectedPoints(current.board, current.size, index);
      points ??= new Set();
      const remove = group.every(point => points.has(point));
      for (const point of group) {
        if (remove) points.delete(point);
        else points.add(point);
      }
      break;
    }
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
  clearEvaluation();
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

function clearEvaluation() {
  current.result = current.ko = current.initial = current.search_work = current.legal_moves = null;
  current.initial_progress = null;
  renderResult();
  renderSearchCount();
  renderInitialValues();
}

function addMark(point, style) {
  const mark = document.createElement('span');
  mark.className = style;
  mark.setAttribute('aria-hidden', 'true');
  point.append(mark);
  return mark;
}

function requestAnalysis(input, signal, onProgress) {
  return input.calculate
    ? readInitialValues(input, (request, time, progress) => requestPreview(request, signal, time, progress), 120_000, onProgress)
    : requestPreview(input, signal);
}

function requestBoard(calculate = false, signal, onProgress) {
  return requestAnalysis({
    setup: JSON.stringify(editorSetup(current, points)), calculate,
  }, signal, onProgress);
}

function requestBranch(base, moves, calculate = false, signal, onProgress) {
  return requestAnalysis({
    setup: JSON.stringify(editorSetup(base)), moves, calculate,
  }, signal, onProgress);
}

function stopCalculation() {
  const previous = activeCalculation;
  activeCalculation = null;
  previous?.abort();
}

async function calculateInitialValues(retry = false) {
  if (!canPlay() || (!retry && (activeCalculation || current.result))) return;
  stopCalculation();
  const calculation = new AbortController();
  activeCalculation = calculation;
  announce('');
  renderResult(t('計算中…', 'Analyzing…'));
  const continuation = Boolean(branchBase);
  const onProgress = entry => {
    if (activeCalculation === calculation) showInitialValue(entry);
  };
  try {
    const preview = continuation
      ? await requestBranch(branchBase, branchMoves, true, calculation.signal, onProgress)
      : await requestBoard(true, calculation.signal, onProgress);
    if (activeCalculation !== calculation) return;
    activeCalculation = null;
    if (preview.initial == null) preview.initial_progress = current.initial_progress;
    render(preview, continuation);
  } catch (error) {
    if (activeCalculation !== calculation) return;
    activeCalculation = null;
    renderResult(current.result, current.ko);
    announce(error.message ?? String(error), true);
  }
}

function tryMove(point) {
  if (!canPlay()) return;
  return run(async () => {
    const base = branchBase ?? { ...current, move_points: [...points] };
    const moves = [...branchMoves, point];
    const preview = await requestBranch(base, moves);
    branchBase = base;
    branchMoves = moves;
    render(preview, true);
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
  const solution = fixture.initial_values;
  const response = await fetch(solution?.url ?? fixture.url);
  if (!response.ok) throw new Error(t('例題を読み込めませんでした。', 'Could not load this example.'));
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
        if (!entry) throw new Error(t('保存した問題が見つかりません。', 'Saved problem not found.'));
        preview = await requestPreview({ sgf: entry.sgf });
        savedId = entry.id;
        problemTitle.value = entry.title;
      }

      titleFromExample = null;
      selectedProblem = value;
      setTool('moves');
      updateExamples();
      render(preview);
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
  titleFromExample = null;
  const size = 9;
  savedId = null;
  problemTitle.value = '';
  selectedProblem = 'draft';
  setTool('B');
  updateExamples();
  render({ size, board: Array(size * size).fill(null), targets: [], turn: 'B', move_points: null });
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
problemTitle.addEventListener('input', () => {
  titleFromExample = null;
  renderHeading();
});
example.addEventListener('change', () => selectExample(example.value));
toggleSolveSettings.addEventListener('click', () => solveSettings.showModal());
memoryLimit.addEventListener('change', () => {
  if (boardWorker) releaseWorker(boardWorker);
  if (!current?.initial) calculateInitialValues(true);
});
playPass.addEventListener('click', () => tryMove(null));
undoPlay.addEventListener('click', () => run(async () => {
  const moves = branchMoves.slice(0, -1);
  if (!moves.length) {
    render(branchBase);
    return;
  }
  const preview = await requestBranch(branchBase, moves);
  branchMoves = moves;
  render(preview, true);
}));
resetPlays.addEventListener('click', () => run(() => render(branchBase)));
save.addEventListener('click', () => run(async () => {
  const preview = await requestBoard();
  const problems = savedProblems();
  const existing = problems.find(problem => problem.id === savedId);
  const title = problemTitle.value.trim() || existing?.title || t(`保存した問題 ${problems.length + 1}`, `Saved problem ${problems.length + 1}`);
  const id = existing?.id ?? `saved-${Date.now()}`;
  if (existing) Object.assign(existing, { title, sgf: preview.sgf });
  else problems.push({ id, title, sgf: preview.sgf });
  try {
    localStorage.setItem(storageKey, JSON.stringify(problems));
  } catch {
    throw new Error(t('このブラウザに登録できませんでした。', 'Could not save to this browser.'));
  }
  titleFromExample = null;
  savedId = selectedProblem = id;
  problemTitle.value = title;
  updateExamples();
  renderHeading();
  announce(t('登録しました。', 'Saved.'));
}));

function updateSizes() {
  boardSize.replaceChildren(...Array.from({ length: 19 }, (_, i) => new Option(t(`${i + 1} 路`, `${i + 1}×${i + 1}`), String(i + 1))));
  if (current) boardSize.value = String(current.size);
}
updateSizes();

document.addEventListener('golver-language', () => {
  updateLabels();
  updateSizes();
  if (titleFromExample) problemTitle.value = exampleTitle(titleFromExample);
  updateExamples();
  announce('');
  if (!current) return;
  renderHeading();
  renderBoard();
  renderResult(activeCalculation ? t('計算中…', 'Analyzing…') : current.result, current.ko);
  renderSearchCount();
  renderInitialValues();
  updateControls();
});

try {
  const response = await fetch('./examples/index.json');
  if (!response.ok) throw new Error(t('探索結果を取得できませんでした', 'Could not load the results.'));
  const fixtures = await response.json();
  if (!Array.isArray(fixtures) || !fixtures.length) throw new Error(t('例題がありません。', 'No examples available.'));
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
