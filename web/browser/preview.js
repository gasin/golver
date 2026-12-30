import { language, t } from './i18n.js';
import { exampleTitle, solverError } from './solver-messages.js';
import './icons.js';
import {
  addMark, bindAnalysisDetails, bindNotice, evaluationName, markMove, markPass,
  renderBoardCoordinates, renderResult, renderTurn, renderValues, settledMessage, stoneColor,
} from './analysis-ui.js';
import { bindMobileLayout } from './mobile.js';
import {
  calculateInitialValues as readInitialValues, initialValueText, orderedInitialValues,
} from './initial-values.js';
import {
  boardCoordinate, boardIndex, connectedPoints, distinctTargets, editorSetup, sgfPoint, toggleTarget,
} from './setup.js';
import { moveEvaluation } from './move-evaluation.js';
import { readLink, readSavedProblems } from './problem.js';
import { SolverWorker, VariationCache } from './solver-session.js';
import { bindTransfer } from './transfer.js';

const specVersion = document.querySelector('meta[name="tsumego-spec"]')?.content;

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
const boardSize = document.querySelector('#board-size');
const toPlay = document.querySelector('#to-play');
const tools = [...document.querySelectorAll('input[name="tool"]')];
const workspace = document.querySelector('#workspace');
const reader = document.querySelector('#reader');
const editActions = document.querySelector('#edit-actions');
const boardTools = document.querySelector('#board-tools');
const boardOptions = document.querySelector('#board-options');
const boardHeading = document.querySelector('#board-heading');
const cancelEdit = document.querySelector('#cancel-edit');
const mobileTitle = document.querySelector('#mobile-title');
const editMode = document.querySelector('#edit-mode');
const analysisMode = document.querySelector('#analysis-mode');
const solveNote = document.querySelector('#solve-note');
const boardDescription = document.querySelector('#board-description');
const turn = document.querySelector('#turn');
const editTitle = document.querySelector('#edit-title');
const solveSettings = document.querySelector('#solve-settings');
const toggleSolveSettings = document.querySelector('#toggle-solve-settings');
const memoryLimit = document.querySelector('#memory-limit');
const save = document.querySelector('#save');
const announce = bindNotice(document.querySelector('#notice'));
const continuationControls = document.querySelector('#continuation-controls');
const playPass = document.querySelector('#pass');
const undoPlay = document.querySelector('#undo');
const resetPlays = document.querySelector('#reset');

let current = null;
let problemName = '';
let titleFromExample = null;
let mode = 'view';
let selectedProblem = '';
let activeTool = 'moves';
let points = null;
let savedId = null;
let busy = false;
const boardWorker = new SolverWorker();
const analysisWorker = new SolverWorker();
const variations = new VariationCache();
let activeCalculation = null;
let requestId = 0;
let branchBase = null;
let branchMoves = [];
let editOrigin = null;
let editBaseline = null;

class DisplayError extends Error {}

function showError(error, fallback) {
  const message = error instanceof DisplayError ? error.message : fallback?.();
  announce(message || t('処理に失敗しました。もう一度お試しください。', 'Something went wrong. Please try again.'), true);
}

function savedProblems({ forSave = false } = {}) {
  try {
    return readSavedProblems(localStorage.getItem(storageKey), { forSave });
  } catch {
    if (!forSave) return [];
    throw new DisplayError(t('保存済みの問題を読み込めないため、保存を中止しました。',
      'Could not read saved problems. Nothing was saved.'));
  }
}

function selectedFixture() {
  return /^\d+$/.test(selectedProblem) ? defaults[Number(selectedProblem)] : undefined;
}

function currentTitle() {
  return exampleTitle(titleFromExample, language) || problemName;
}

function defaultProblemName() {
  const number = savedProblems().length + 1;
  return t(`保存した問題 ${number}`, `Saved problem ${number}`);
}

function updateExamples() {
  const specification = document.createElement('optgroup');
  specification.label = t('仕様書の例題', 'Specification examples');
  const recommended = document.createElement('optgroup');
  recommended.label = t('その他のサンプル', 'More examples');
  for (const [index, fixture] of defaults.entries()) {
    const group = fixture.spec_example ? specification : recommended;
    group.append(new Option(exampleTitle(fixture, language), String(index)));
  }
  const saved = document.createElement('optgroup');
  saved.label = t('このブラウザの問題', 'Saved on this browser');
  for (const entry of savedProblems()) saved.append(new Option(entry.title, entry.id));
  const options = [specification, recommended, saved].filter(group => group.children.length > 0);
  if (!selectedProblem) options.unshift(new Option(t('問題を選択', 'Choose a problem'), ''));
  else if (![...specification.children, ...recommended.children, ...saved.children].some(option => option.value === selectedProblem)) {
    options.unshift(new Option(currentTitle() || t('新規問題', 'New problem'), selectedProblem));
  }

  example.replaceChildren(...options);
  example.value = selectedProblem;
}

function renderHeading() {
  boardHeading.textContent = currentTitle() || (current ? t('新規問題', 'New problem') : t('盤面', 'Board'));
  editTitle.textContent = boardHeading.textContent;
  const selected = example.selectedOptions[0];
  if (selectedProblem && selected?.value === selectedProblem && selected.text !== boardHeading.textContent) {
    selected.text = boardHeading.textContent;
  }
  mobileTitle.textContent = boardHeading.textContent;
  example.title = boardHeading.textContent;
}

function setTool(value) {
  activeTool = value;
  for (const input of tools) input.checked = input.value === value;
}

// Preserve the displayed variation before editing the starting diagram.
// The editor mutates board entries and keeps its playing area in a separate Set.
function rememberView() {
  if (!current) return null;
  return structuredClone({
    position: { ...current, move_points: points === null ? null : [...points] },
    branchBase, branchMoves, selectedProblem, savedId, titleFromExample,
    problemName, url: location.href,
  });
}

// Compare the diagram itself so that reverting an edit clears the warning.
function rememberDiagram() {
  editBaseline = JSON.stringify(editorSetup(current, points));
}

function hasUnsavedChanges() {
  return mode === 'edit' && editBaseline !== null && JSON.stringify(editorSetup(current, points)) !== editBaseline;
}

function cancelEditing() {
  announce('');
  if (!editOrigin) {
    // An incomplete diagram opened directly has no previous analysis.
    clearLink();
    return selectExample('0');
  }
  const { position, url } = editOrigin;
  ({ branchBase, branchMoves, selectedProblem, savedId, titleFromExample, problemName } = editOrigin);
  const restored = new URL(url);
  const lang = new URL(location.href).searchParams.get('lang');
  if (lang) restored.searchParams.set('lang', lang);
  history.replaceState(null, '', restored);
  updateExamples();
  render(position, !!branchBase);
  setMode('view');
}

function setMode(value) {
  mode = value;
  const editing = mode === 'edit';
  if (editing) {
    stopCalculation();
    if (branchBase) render(branchBase);
    clearReaderSpace();
  }
  if (editing && current) rememberDiagram();
  if (!editing) editOrigin = editBaseline = null;
  workspace.dataset.mode = mode;
  example.hidden = editing;
  reader.hidden = editing;
  turn.hidden = editing;
  editActions.hidden = boardTools.hidden = boardOptions.hidden = editTitle.hidden = !editing;
  renderHeading();
  if (current) renderBoard();
  updateControls();
  if (!editing) calculateInitialValues();
}

function isSettled() {
  return current?.legal_moves?.length === 0 || current?.initial?.length === 0;
}

function solveMessage() {
  if (!current) return '';
  if (!current.targets.length && !branchBase) return t('対象石を指定してください。', 'Select a target stone.');
  if (points === null) return t('着手範囲を指定してください。', 'Select the playing area.');
  if (isSettled() && current.result) {
    return current.result === 'Ko' || current.revisits?.at(-1)?.ruling ? '' : settledMessage();
  }
  if (current.search_work?.memory_limited) {
    const limit = current.search_work.memory_limit_mib;
    const missing = current.result === 'Unknown' ? t('結果', 'the outcome') : t('初手ごとの値', 'all first-move outcomes');
    return t(`メモリ上限（${limit} MiB）内で${missing}を確定できませんでした。`, `Could not determine ${missing} within ${limit} MiB.`);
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
  example.disabled = editing || busy;
  cancelEdit.disabled = toggleSolveSettings.disabled = memoryLimit.disabled = busy;
  for (const [button,active] of [[editMode,editing],[analysisMode,!editing]]) {
    button.disabled = busy || !current || active;
    if (active) button.setAttribute('aria-current','page');
    else button.removeAttribute('aria-current');
  }
  updateTransfer({
    busy, editing, target: Boolean((branchBase ?? current)?.targets.length),
    area: points !== null, moves: branchMoves.length,
  });

  const canEdit = editing && current !== null && !busy;
  boardSize.disabled = toPlay.disabled = !canEdit;
  for (const input of tools) input.disabled = !canEdit;
  const hasTarget = Boolean(current?.targets.length);
  continuationControls.hidden = editing || !current || points === null;
  playPass.hidden = !canPlay() || (current.legal_moves != null && !current.legal_moves.includes(null));
  playPass.disabled = busy || playPass.hidden;
  undoPlay.disabled = resetPlays.disabled = busy || !branchBase;
  save.disabled = !canEdit || !hasTarget;

  solveNote.textContent = solveMessage();
  solveNote.hidden = !solveNote.textContent;
  solveNote.classList.toggle('settled', isSettled());
}

function warmWorkers() {
  const limit = Number(memoryLimit.value);
  boardWorker.warm(limit);
  analysisWorker.warm(limit);
}

function requestPreview(input, signal, timeLimit = Infinity, onProgress) {
  if (signal?.aborted) return Promise.reject(signal.reason);
  const id = ++requestId;
  const limit = Number(memoryLimit.value);
  return new Promise((resolve, reject) => {
    const unavailable = () => t('ソルバを読み込めませんでした。もう一度お試しください。', 'Could not load the solver. Please try again.');
    // Split retries can also request a board replay under the analysis signal.
    const slot = signal ? analysisWorker : boardWorker;
    let activeWorker;
    try {
      activeWorker = slot.get();
    } catch {
      reject(new DisplayError(unavailable()));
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
      slot.discard(activeWorker);
      finish(new DisplayError(message));
    }
    function onMessage({ data }) {
      if (data.id !== id) return;
      if (data.initialValue) {
        onProgress?.(data.initialValue);
        return;
      }
      if (!data.reusable) slot.discard(activeWorker);
      if (data.memoryLimit !== undefined && input.calculate) {
        finish(null, {
          ...current, move_points: [...points], initial: null,
          result: input.solveMode === 'value' ? 'Unknown' : (current.result ?? 'Unknown'),
          search_work: { memory_limited: true, memory_limit_mib: data.memoryLimit },
        });
        return;
      }
      finish(data.error && new DisplayError(solverError(data.error, language)), data.preview);
    }
    function onError() { restart(unavailable()); }
    function onAbort() {
      slot.discard(activeWorker);
      finish(signal.reason);
    }
    signal?.addEventListener('abort', onAbort, { once: true });
    activeWorker.addEventListener('message', onMessage);
    activeWorker.addEventListener('error', onError);
    try {
      activeWorker.postMessage({ id, ...input, memoryLimit: limit, specVersion });
    } catch {
      restart(unavailable());
    }
  });
}

// When the result table shrinks mid-search, keep enough space below the
// board that the browser cannot clamp the current scroll position.
function reserveReaderSpace() {
  if (compact.matches) return;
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
  renderResult(preview.result);
  renderInitialValues();
  renderBoard();
  updateControls();
  calculateInitialValues();
}

function displayedInitialValues(preview) {
  return preview.initial ?? orderedInitialValues(preview.initial_progress ?? [], defending(preview));
}

function renderInitialValues() {
  const moves = displayedInitialValues(current);
  const settledKo = isSettled() && current.result === 'Ko' ? current.ko : null;
  renderValues(current.size, moves, moveEvaluations(current, moves), settledKo, current.revisits?.at(-1)?.ruling);
}

function defending(preview) {
  const target = preview.targets[0];
  return target && preview.board[boardIndex(target, preview.size)]?.color === preview.turn;
}

function moveEvaluations(preview, moves = displayedInitialValues(preview)) {
  const evaluations = new Map();
  for (const [point, value] of moves) {
    const evaluation = moveEvaluation(preview, value, defending(preview));
    if (evaluation) evaluations.set(point, evaluation);
  }
  return evaluations;
}

function showInitialValue(entry) {
  const [move, value] = entry;
  current.initial_progress ??= [];
  if (current.initial_progress.some(([point]) => point === move)) return;
  current.initial_progress = [...current.initial_progress, entry];
  renderInitialValues();
  const evaluation = moveEvaluation(current, initialValueText(value), defending(current));
  if (move === 'pass') {
    markPass(playPass, evaluation);
    return;
  }
  const point = board.children[boardIndex(move, current.size)];
  if (!point || !evaluation) return;
  markMove(point, evaluation);
  if (point.hasAttribute('aria-label')) {
    point.setAttribute('aria-label', `${point.getAttribute('aria-label')}${t('、', ', ')}${evaluationName(evaluation)}`);
  }
}

function renderBoard() {
  const editing = mode === 'edit';
  board.replaceChildren();
  renderBoardCoordinates(current.size);
  const lastMove = branchMoves.at(-1);
  renderTurn(turn, current.turn, branchMoves, isSettled());
  const stonesByColor = { B: [], W: [] };
  const targets = new Set(current.targets);
  const playable = canPlay();
  const legal = current.legal_moves
    ? new Set(current.legal_moves)
    : current.initial && new Set(current.initial.map(([move]) => move));
  const evaluations = editing ? new Map() : moveEvaluations(current);
  for (const [i, stone] of current.board.entries()) {
    const name = sgfPoint(i, current.size);
    const play = playable && !stone && (legal ? legal.has(name) : points.has(name));
    const point = document.createElement(editing || play ? 'button' : 'span');
    point.className = 'point';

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
      if (isTarget) labels.push(t('対象石', 'Target'));
      if (isMove) labels.push(t('着手範囲内', 'In playing area'));
      point.setAttribute('aria-label', labels.join(t('、', ', ')));
      const marked = { moves: isMove, point: isMove, target: isTarget };
      if (activeTool in marked) point.setAttribute('aria-pressed', String(marked[activeTool]));
      point.addEventListener('click', () => editPoint(i, name));
    } else if (play) {
      point.type = 'button';
      const move = t(`${coordinate}に${stoneColor(current.turn)}を打つ`, `Play ${stoneColor(current.turn)} at ${coordinate}`);
      point.setAttribute('aria-label', evaluation ? `${move}${t('、', ', ')}${evaluationName(evaluation)}` : move);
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
    targets.size ? `${t('対象石', 'Target')} ${[...targets].map(point => boardCoordinate(point, current.size)).join(t('、', ', '))}` : '',
    points?.size ? `${t('着手範囲', 'Playing area')} ${[...points].map(point => boardCoordinate(point, current.size)).join(t('、', ', '))}` : '',
  ].filter(Boolean).join(t('。', '. '));
  markPass(playPass, evaluations.get('pass'));
}

function editPoint(index, name) {
  if (mode !== 'edit' || busy) return;
  const stone = current.board[index];
  switch (activeTool) {
    case 'B':
    case 'W':
      current.board[index] = stone?.color === activeTool ? null : { color: activeTool, fixed: false };
      // Placing a stone may join previously separate marked chains.
      current.targets = distinctTargets(current.board, current.size, current.targets.filter(t => t !== name));
      break;
    case 'erase':
      if (!stone) return;
      current.board[index] = null;
      current.targets = current.targets.filter(target => target !== name);
      break;
    case 'target': {
      if (!stone) {
        announce(t('石のある交点を選んでください。', 'Select a point occupied by a stone.'), true);
        return;
      }
      const targets = toggleTarget(current, index);
      if (!targets) {
        announce(t('別の色を選ぶには、今の対象石をすべて解除してください。',
          'Clear all targets before choosing the other color.'), true);
        return;
      }
      current.targets = targets;
      break;
    }
    case 'point':
    case 'moves': {
      const group = activeTool === 'point' ? [name] : connectedPoints(current.board, current.size, index);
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
  if (location.hash || location.search.includes('example=')) clearLink();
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
  current.revisits = [];
  renderResult();
  renderInitialValues();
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

async function requestBranch(base, moves, calculate = false, signal, onProgress) {
  const setup = JSON.stringify(editorSetup(base));
  if (!calculate) {
    const cached = variations.get(setup, moves);
    if (cached) return cached;
  }
  const preview = await requestAnalysis({ setup, moves, calculate }, signal, onProgress);
  if (!signal?.aborted) variations.save(setup, moves, preview);
  return preview;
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
  renderResult('Analyzing');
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
    renderResult(current.result);
    showError(error);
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

async function run(operation, fallback) {
  if (busy) return;
  busy = true;
  updateControls();
  announce('');
  try { await operation(); }
  catch (error) { showError(error, fallback); }
  finally { busy = false; updateControls(); }
}

async function loadFixture(fixture) {
  const solution = fixture.initial_values;
  let sgf;
  try {
    const response = await fetch(new URL(solution?.url ?? fixture.url, import.meta.url));
    if (!response.ok) throw new Error();
    if (solution) {
      const saved = await response.json();
      if (specVersion && saved.spec_version === specVersion) return saved;
      // A cached result from another version can contain four ko fields
      // and obsolete legal moves. Reuse only the setup and solve it again.
      sgf = saved.sgf;
    } else {
      sgf = await response.text();
    }
  } catch {
    throw new DisplayError(t('例題を読み込めませんでした。', 'Could not load this example.'));
  }
  return requestPreview({ sgf });
}

function selectExample(value) {
  if (!value || value === selectedProblem) return;
  return run(async () => {
    try {
      const fixture = /^\d+$/.test(value) ? defaults[Number(value)] : undefined;
      let preview;
      let title = '';
      if (fixture) {
        preview = await loadFixture(fixture);
      } else {
        const entry = savedProblems().find(problem => problem.id === value);
        if (!entry) throw new DisplayError(t('保存した問題が見つかりません。', 'Saved problem not found.'));
        preview = await requestPreview({ sgf: entry.sgf });
        title = entry.title;
      }

      if (preview.move_points === null) editOrigin = rememberView();
      if (current) clearLink();
      savedId = fixture ? null : value;
      problemName = title;
      titleFromExample = fixture;
      selectedProblem = value;
      setTool('moves');
      updateExamples();
      render(preview);
      if (preview.move_points === null) setMode('edit');
      else if (mode === 'edit') setMode('view');
    } catch (error) {
      updateExamples();
      throw error;
    }
  });
}

// Keep the original setup and trial moves separate even after captures.
async function snapshot(validate = false) {
  const setup = branchBase ? editorSetup(branchBase) : editorSetup(current,points);
  const preview = await requestPreview({ setup:JSON.stringify(setup), moves:validate ? [] : undefined });
  return {
    sgf:preview.sgf, turn:setup.turn, moves:branchMoves.slice(),
    title:currentTitle(),
  };
}

function clearLink() {
  const url = new URL(location.href);
  url.hash = '';
  url.searchParams.delete('edit');
  url.searchParams.delete('example');
  history.replaceState(null,'',url);
}

function openDiagram(setup,title) {
  // Replacing an edit keeps the original analysis as the cancel destination.
  if (mode !== 'edit') editOrigin = rememberView();
  clearLink();
  loadDraft(setup,title,true);
}

function loadDraft(setup,title,edit,continuation,moves = []) {
  titleFromExample = savedId = null;
  selectedProblem = 'draft';
  problemName = title.trim();
  setTool(setup.targets.length ? 'moves' : 'target');
  updateExamples();
  // Enter edit mode before rendering to avoid starting a search on import.
  if (mode !== 'edit') setMode('edit');
  if (continuation) {
    branchBase = setup;
    branchMoves = moves;
  }
  render(continuation ?? setup, Boolean(continuation));
  if (edit) rememberDiagram();
  else setMode('view');
}

const compact = matchMedia('(max-width: 47.99rem)');
bindMobileLayout({
  picker: 'example',
  menu: ['share', 'toggle-solve-settings', 'language', 'show-help'],
  placements: [
    ['new-problem', 'mobile-create'],
    ['reader', 'board-top'],
  ],
});
bindAnalysisDetails();
compact.addEventListener('change', clearReaderSpace);
const updateTransfer = bindTransfer({ createBlank, openDiagram, defaultProblemName, hasUnsavedChanges, snapshot, run, announce });
cancelEdit.onclick = cancelEditing;
function startEditing() {
  editOrigin = rememberView();
  announce('');
  setMode('edit');
}
editMode.onclick = startEditing;
analysisMode.onclick = () => run(async () => {
  if (points === null || !current.targets.length) throw new DisplayError(solveMessage());
  await snapshot(true);
  setMode('view');
});
function createBlank(title) {
  const size = 9;
  openDiagram({ size, board: Array(size * size).fill(null), targets: [], turn: 'B', move_points: null }, title);
  setTool('B');
}
boardSize.addEventListener('change', () => resizeBoard(Number(boardSize.value)));
for (const input of tools) {
  input.addEventListener('change', () => {
    activeTool = input.value;
    announce(activeTool === 'target'
      ? t('同じ色の連を複数選べます。印を再度押すと解除します。',
        'Select one or more chains of the same color. Tap a mark to remove it.')
      : '');
    renderBoard();
  });
}
toPlay.addEventListener('change', () => {
  current.turn = toPlay.value;
  boardChanged();
});
example.addEventListener('change', () => {
  if (mode === 'edit') {
    example.value = selectedProblem;
    return;
  }
  selectExample(example.value);
});
toggleSolveSettings.addEventListener('click', () => solveSettings.showModal());
memoryLimit.addEventListener('change', () => {
  stopCalculation();
  boardWorker.discard();
  analysisWorker.discard();
  variations.clear();
  warmWorkers();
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
save.addEventListener('click', () => run(saveProblem));

async function saveProblem() {
  const title = currentTitle() || defaultProblemName();
  const preview = await requestBoard();
  const problems = savedProblems({ forSave: true });
  const existing = problems.find(problem => problem.id === savedId);
  const id = existing?.id ?? `saved-${Date.now()}`;
  if (existing) Object.assign(existing, { title, sgf: preview.sgf });
  else problems.push({ id, title, sgf: preview.sgf });
  try {
    localStorage.setItem(storageKey, JSON.stringify(problems));
  } catch {
    throw new DisplayError(t('このブラウザに保存できませんでした。', 'Could not save to this browser.'));
  }
  titleFromExample = null;
  savedId = selectedProblem = id;
  problemName = title;
  rememberDiagram();
  // Closing an updated problem must not restore a stale copy of the saved board.
  if (editOrigin?.savedId === id) {
    clearLink();
    editOrigin = points === null ? null : rememberView();
  }
  updateExamples();
  renderHeading();
  announce(t('保存しました。', 'Saved.'));
}

function updateSizes() {
  boardSize.replaceChildren(...Array.from({ length: 19 }, (_, i) => new Option(t(`${i + 1} 路`, `${i + 1}×${i + 1}`), String(i + 1))));
  if (current) boardSize.value = String(current.size);
}
updateSizes();

document.addEventListener('golver-language', () => {
  updateSizes();
  updateExamples();
  announce('');
  if (!current) return;
  renderHeading();
  renderBoard();
  renderResult(activeCalculation ? 'Analyzing' : current.result);
  renderInitialValues();
  updateControls();
});

// Built-in examples load precomputed results. Start Wasm in parallel.
warmWorkers();
try {
  const response = await fetch(new URL('./examples/index.json', import.meta.url));
  if (!response.ok) throw new Error();
  const fixtures = await response.json();
  if (!Array.isArray(fixtures) || !fixtures.length) throw new Error();
  const samples = fixtures.filter(fixture => fixture.spec_example || fixture.sample);
  if (samples.length) defaults = samples;
} catch {
  // The first built-in example is available even if its index failed to load.
}
updateExamples();
if (location.hash.startsWith('#v1=')) {
  await run(async () => {
    try {
      const { setup, title, moves } = await readLink(location.hash);
      const incomplete = setup.move_points === null;
      const continuation = !incomplete && moves.length ? await requestBranch(setup,moves) : null;
      loadDraft(setup,title,incomplete,continuation,moves);
      if (!incomplete && new URLSearchParams(location.search).has('edit')) {
        const url = new URL(location.href);
        url.searchParams.delete('edit');
        history.replaceState(null, '', url);
        startEditing();
      }
    } catch {
      throw new DisplayError(t('共有リンクが無効です。','Invalid problem link.'));
    }
  });
} else if (!selectedProblem) {
  const requested = new URLSearchParams(location.search).get('example');
  const match = requested ? defaults.findIndex(fixture =>
    (fixture.spec_example ?? fixture.url.split('/').pop().replace(/\.sgf$/, '')) === requested) : -1;
  await selectExample(String(match >= 0 ? match : 0));
}

window.addEventListener('hashchange', () => location.reload());
