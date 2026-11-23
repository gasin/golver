const defaults = [
  { title: '一手で取る', url: './examples/one_move_capture.sgf' },
  { title: '一手で二眼を作る', url: './examples/one_move_two_eyes.sgf' },
];
const storageKey = 'golver.saved-sgf.v1';
const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
const example = document.querySelector('#example');
const board = document.querySelector('#board');
const turn = document.querySelector('#turn');
const sgfInput = document.querySelector('#sgf');
const solve = document.querySelector('#solve');
const load = document.querySelector('#load');
const save = document.querySelector('#save');
const download = document.querySelector('#download');
const result = document.querySelector('#result');
const notice = document.querySelector('#notice');
const tracePanel = document.querySelector('#trace');
const traceReason = document.querySelector('#trace-reason');
const tracePosition = document.querySelector('#trace-position');
const traceMoves = document.querySelector('#trace-moves');
const previous = document.querySelector('#previous');
const next = document.querySelector('#next');

let current = null;
let points = null;
let savedId = null;
let busy = false;
let requestId = 0;
let viewedMove = 0;

function savedProblems() {
  try {
    const data = JSON.parse(localStorage.getItem(storageKey) ?? '[]');
    return Array.isArray(data) ? data.filter(({ id, title, sgf }) =>
      typeof id === 'string' && typeof title === 'string' && typeof sgf === 'string') : [];
  } catch {
    return [];
  }
}

function updateExamples(value) {
  const options = defaults.map(({ title }, index) => new Option(title, String(index)));
  for (const entry of savedProblems()) options.push(new Option(entry.title, entry.id));
  options.push(new Option('貼り付けた SGF', 'paste'));
  example.replaceChildren(...options);
  example.value = value;
}

function updateControls() {
  example.disabled = busy;
  load.disabled = busy || sgfInput.value.trim() === '';
  const canUseBoard = !busy && current !== null && sgfInput.value === current.sgf;
  solve.disabled = !canUseBoard;
  save.disabled = !canUseBoard;
  download.disabled = !canUseBoard;
}

function announce(message, error = false) {
  notice.textContent = message;
  notice.dataset.error = String(error);
}

function requestPreview(sgf, coordinates, calculate = false) {
  const id = ++requestId;
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => finish(new Error('計算に時間がかかっています')), 30000);
    function finish(error, preview) {
      clearTimeout(timeout);
      worker.removeEventListener('message', onMessage);
      worker.removeEventListener('error', onError);
      if (error) reject(error);
      else resolve(preview);
    }
    function onMessage({ data }) {
      if (data.id === id) finish(data.error && new Error(data.error), data.preview);
    }
    function onError() { finish(new Error('ソルバを読み込めませんでした')); }
    worker.addEventListener('message', onMessage);
    worker.addEventListener('error', onError);
    worker.postMessage({ id, sgf, points: coordinates, calculate });
  });
}

function render(preview) {
  current = preview;
  points = preview.move_points === null ? null : new Set(preview.move_points);
  sgfInput.value = preview.sgf;
  viewedMove = 0;
  result.textContent = preview.result ?? '';
  renderBoard();
  renderTrace();
}

function renderBoard() {
  const step = viewedMove === 0 ? null : current.trace.steps[viewedMove - 1];
  const snapshot = step ? step.board : current.board;
  board.replaceChildren();
  board.style.setProperty('--size', current.size);
  turn.textContent = step ? `${viewedMove}手目 ${moveLabel(step)} の後` : (current.turn === 'B' ? '黒番' : '白番');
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
    function mark() {
      point.setAttribute('aria-pressed', String(points?.has(name) ?? false));
      point.querySelector('.move-point')?.remove();
      if (points?.has(name)) addMark(point, 'move-point');
    }
    if (stone) addMark(point, 'stone ' + (stone.color === 'B' ? 'black' : 'white') + (stone.fixed ? ' fixed' : ''));
    if (name === current.target && (!step || stone)) addMark(point, 'target');
    if (step) {
      point.disabled = true;
      if (name === step.point) addMark(point, 'last-move');
    } else {
      mark();
    }
    point.addEventListener('click', () => {
      if (busy || sgfInput.value !== current.sgf) return;
      points ??= new Set();
      if (!points.delete(name)) points.add(name);
      mark();
      clearTrace();
    });
    board.append(point);
  }
}

function moveLabel(step) {
  return `${step.color === 'B' ? '黒' : '白'} ${step.point ?? 'パス'}`;
}

function renderTrace() {
  const trace = current.trace;
  tracePanel.hidden = !trace;
  if (!trace) return;
  traceReason.textContent = trace.reason === 'board'
    ? (current.result === 'Dead' ? '対象の連を捕獲して確定' : '対象の連の無条件生が確定')
    : trace.reason === 'passes' ? '双方のパス後に、攻め側の仕掛けを評価して確定'
    : `${trace.first_seen_at === 0 ? '初期局面' : `${trace.first_seen_at}手目の局面`}と同じ探索状態に戻ったため確定`;
  const labels = ['初期局面', ...trace.steps.map((step, i) => `${i + 1} ${moveLabel(step)}`)];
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
  result.textContent = '';
}

function addMark(point, style) {
  const mark = document.createElement('span');
  mark.className = style;
  mark.setAttribute('aria-hidden', 'true');
  point.append(mark);
}

function selectedPoints() {
  return points === null ? undefined : JSON.stringify([...points].sort().map(name =>
    [name.charCodeAt(0) - 97, name.charCodeAt(1) - 97]));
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
      const response = await fetch(builtIn.url);
      if (!response.ok) throw new Error('例題を読み込めませんでした');
      render(await requestPreview(await response.text()));
      savedId = null;
    } else if (value !== 'paste') {
      const entry = savedProblems().find(problem => problem.id === value);
      if (!entry) throw new Error('保存した問題が見つかりません');
      render(await requestPreview(entry.sgf));
      savedId = entry.id;
    } else {
      sgfInput.focus();
    }
  });
}

example.addEventListener('change', () => selectExample(example.value));
previous.addEventListener('click', () => showMove(viewedMove - 1));
next.addEventListener('click', () => showMove(viewedMove + 1));
sgfInput.addEventListener('input', () => {
  example.value = 'paste';
  clearTrace();
  updateControls();
});
load.addEventListener('click', () => run(async () => {
  render(await requestPreview(sgfInput.value));
  savedId = null;
  example.value = 'paste';
}));
solve.addEventListener('click', () => run(async () => {
  result.textContent = '計算中…';
  try { render(await requestPreview(current.sgf, selectedPoints(), true)); }
  catch (error) { result.textContent = ''; throw error; }
}));
save.addEventListener('click', () => run(async () => {
  const preview = await requestPreview(current.sgf, selectedPoints());
  const problems = savedProblems();
  const existing = problems.find(problem => problem.id === savedId);
  if (existing) existing.sgf = preview.sgf;
  else {
    savedId = `saved-${Date.now()}`;
    problems.push({ id: savedId, title: `保存した問題 ${problems.length + 1}`, sgf: preview.sgf });
  }
  localStorage.setItem(storageKey, JSON.stringify(problems));
  updateExamples(savedId);
  announce('このブラウザに保存しました。');
}));
download.addEventListener('click', () => run(async () => {
  const preview = await requestPreview(current.sgf, selectedPoints());
  const url = URL.createObjectURL(new Blob([preview.sgf], { type: 'application/x-go-sgf' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = 'problem.sgf';
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}));

updateExamples('0');
selectExample('0');
