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

let current = null;
let points = null;
let savedId = null;
let busy = false;
let requestId = 0;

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
  board.replaceChildren();
  board.style.setProperty('--size', preview.size);
  turn.textContent = preview.turn === 'B' ? '黒番' : '白番';
  result.textContent = preview.result ?? '';
  for (const [i, stone] of preview.board.entries()) {
    const x = i % preview.size;
    const y = Math.floor(i / preview.size);
    const name = String.fromCharCode(97 + x, 97 + y);
    const point = document.createElement('button');
    point.type = 'button';
    point.className = 'point';
    if (x === 0) point.classList.add('edge-left');
    if (x === preview.size - 1) point.classList.add('edge-right');
    if (y === 0) point.classList.add('edge-top');
    if (y === preview.size - 1) point.classList.add('edge-bottom');
    point.setAttribute('aria-label', name);
    function mark() {
      point.setAttribute('aria-pressed', String(points?.has(name) ?? false));
      point.querySelector('.move-point')?.remove();
      if (points?.has(name)) addMark(point, 'move-point');
    }
    if (stone) addMark(point, 'stone ' + (stone.color === 'B' ? 'black' : 'white') + (stone.fixed ? ' fixed' : ''));
    if (name === preview.target) addMark(point, 'target');
    mark();
    point.addEventListener('click', () => {
      if (busy || sgfInput.value !== current.sgf) return;
      points ??= new Set();
      if (!points.delete(name)) points.add(name);
      mark();
      result.textContent = '';
    });
    board.append(point);
  }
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
sgfInput.addEventListener('input', () => {
  example.value = 'paste';
  result.textContent = '';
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
