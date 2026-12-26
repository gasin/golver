// Replay moves from the starting diagram to preserve captures and ko history.
import { sgfPoint } from './setup.js';

export const maxFileBytes = 1024 * 1024;
const maxPayload = 16384;

function check(ok) {
  if (!ok) throw new Error('Invalid problem');
}

// The picker can show readable entries, but saving a filtered list would lose data.
export function readSavedProblems(raw, { forSave = false } = {}) {
  const data = JSON.parse(raw ?? '[]');
  check(Array.isArray(data));
  const entries = data.filter(entry =>
    typeof entry?.id === 'string' && typeof entry.title === 'string' && typeof entry.sgf === 'string');
  check(!forSave || entries.length === data.length);
  return entries;
}

// Read only the first setup node. Unlike the solver's input, editor drafts
// need not have PL, TR or XQ. Never interpret properties inside comments.
export function readDiagram(source) {
  check(typeof source === 'string');
  if (source.length > maxFileBytes || new TextEncoder().encode(source).length > maxFileBytes) {
    throw new RangeError('SGF too large');
  }
  const text = source.trim();
  check(text.endsWith(')'));
  const start = /^\(\s*;\s*/.exec(text);
  check(start);
  let at = start[0].length;
  const props = new Map();
  const key = /([A-Za-z]+)\s*/y;
  const value = /\[((?:\\[\s\S]|[^\\\]])*)\]\s*/y;
  while (![';', '(', ')'].includes(text[at])) {
    key.lastIndex = at;
    const name = key.exec(text)?.[1];
    check(name && !props.has(name));
    at = key.lastIndex;
    const values = [];
    do {
      value.lastIndex = at;
      const match = value.exec(text);
      check(match);
      values.push(match[1].replace(/\\([\s\S])/g, '$1').trim());
      at = value.lastIndex;
    } while (text[at] === '[');
    props.set(name, values);
  }
  const one = (key, fallback) => {
    if (!props.has(key)) return fallback;
    check(props.get(key).length === 1);
    return props.get(key)[0];
  };
  const rawSize = one('SZ', '19');
  check(/^\d+$/.test(rawSize));
  const size = Number(rawSize);
  const turn = one('PL', 'B');
  check(one('GM','1') === '1' && Number.isInteger(size) && size >= 1 && size <= 19);
  check(turn === 'B' || turn === 'W');
  const board = Array(size * size).fill(null);
  function indices(name) {
    const points = new Set();
    const entries = props.get(name) ?? [];
    check(entries.length <= size * size);
    for (const range of entries) {
      if (name === 'XQ' && entries.length === 1 && !range) continue;
      check(/^[a-s]{2}(:[a-s]{2})?$/.test(range));
      const [a,b] = range.split(':');
      const xy = p => [...p].map(c => c.charCodeAt(0) - 97);
      const [x,y] = xy(a), [right,bottom] = xy(b ?? a);
      check(x <= right && y <= bottom && right < size && bottom < size);
      for (let j = y; j <= bottom; j++) {
        for (let i = x; i <= right; i++) points.add(j * size + i);
      }
    }
    return [...points];
  }
  for (const color of ['B','W']) {
    for (const i of indices('A' + color)) {
      check(!board[i]);
      board[i] = { color, fixed: false };
    }
  }
  check(board.some(Boolean));
  // Ordinary SGFs also use triangles as annotations. Do not guess which
  // chain to defend if the diagram is ambiguous.
  const marks = indices('TR');
  const targets = marks.length === 1 && board[marks[0]] ? [sgfPoint(marks[0], size)] : [];
  const move_points = props.has('XQ') ? indices('XQ').map(i => sgfPoint(i, size)).sort() : null;
  return { size, turn, board, targets, move_points };
}

export function withLine(sgf, turn, moves) {
  const colors = turn === 'W' ? 'WB' : 'BW';
  return sgf.trimEnd().slice(0, -1) + moves.map((p,i) => ';' + colors[i % 2] + '[' + (p ?? '') + ']').join('') + ')';
}

// Bound decoded data as well as the fragment itself before passing anything
// to the worker. A compressed URL is untrusted input.
async function transform(bytes, stream) {
  const reader = new Blob([bytes]).stream().pipeThrough(stream).getReader();
  const out = new Uint8Array(maxPayload);
  let count = 0;
  for (;;) {
    const {done, value} = await reader.read();
    if (done) return out.subarray(0,count);
    if (count + value.length > maxPayload) {
      await reader.cancel();
      throw new Error('Problem too large');
    }
    out.set(value,count);
    count += value.length;
  }
}

export async function problemUrl(page, {sgf, title = '', moves, analysis = false}) {
  // Keep the page, but drop the sender's query, including any legacy edit flag.
  const url = new URL('./', page);
  check(Array.isArray(moves));
  const payload = [sgf, title.slice(0,80), moves];
  if (analysis) payload.push('analysis');
  const data = new TextEncoder().encode(JSON.stringify(payload));
  check(data.length <= maxPayload);
  const packed = await transform(data, new CompressionStream('deflate'));
  url.hash = 'v1=' + btoa(String.fromCharCode(...packed)).replaceAll('+','-').replaceAll('/','_').replace(/=+$/, '');
  return url.href;
}

export async function readLink(hash, collection = []) {
  check(hash.length <= maxPayload * 2 && /^#v1=[\w-]+$/.test(hash));
  const bytes = Uint8Array.from(atob(hash.slice(4).replaceAll('-','+').replaceAll('_','/')), c => c.charCodeAt(0));
  const data = await transform(bytes, new DecompressionStream('deflate'));
  const payload = JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(data));
  check(Array.isArray(payload) && (payload.length === 3 || payload.length === 4));
  const [sgf,title,moves,tab] = payload;
  const setup = readDiagram(sgf);
  // Collections may target several chains. Use only the matching published
  // SGF for those problems, never an ambiguous diagram in the editor.
  check(collection.length ? collection.some(p => p.sgf === sgf) : setup.targets.length === 1);
  check(typeof title === 'string' && title.length <= 80);
  check(Array.isArray(moves) && moves.every(p => p === null ||
    (typeof p === 'string' && /^[a-s]{2}$/.test(p) && setup.move_points?.includes(p))));
  check(!moves.length || setup.move_points !== null);
  check(tab === undefined || tab === 'analysis');
  return {sgf,title,moves,setup,analysis:tab === 'analysis'};
}
