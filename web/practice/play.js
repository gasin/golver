const el = id => document.getElementById(id);
const point = m => m === null ? 'パス' : m[0].toUpperCase() + (9 - (m.charCodeAt(1)-97));
const outcome = key => ({Alive:t('生き','Alive'), Dead:t('死に','Dead'), Ko:t('コウ','Ko')})[key];
const solvedIds = new Set();
const numberLabel = i => (solvedIds.has(puzzles[i].id) ? '✓ ' : '')+t('第 '+(i+1)+' 問','Problem '+(i+1));
el('board').style.setProperty('--span',span);
el('board').style.setProperty('--rows',rows);
let worker, index, puzzle, history, busy, failed, editingReply;

const details = el('ko-details');
const detailsKey = 'golver.practice.koDetails';
try {
  details.open = localStorage.getItem(detailsKey) === 'open';
} catch { /* Local files may have no storage access. */ }
details.ontoggle = () => {
  try {
    localStorage.setItem(detailsKey, details.open ? 'open' : 'closed');
  } catch { /* Keep the in-page preference when storage is unavailable. */ }
};

function showKoDetails(value) {
  details.hidden = value?.[0] !== 'Ko';
  const pair = start => details.hidden ? '' :
    '(' + value.slice(start, start + 2).join(', ').replaceAll('-', '−') + ')';
  el('ko-mu').textContent = pair(1);
  el('ko-beta').textContent = pair(3);
}

function select(n) {
  worker?.terminate();
  index = (n + puzzles.length) % puzzles.length;
  puzzle = puzzles[index];
  el('pick').selectedIndex = index;
  editingReply = false;
  const w = new Worker('../worker.js', {type:'module'});
  worker = w;
  w.onerror = () => { if (worker === w) error(); };
  let replyReady;
  w.onmessage = async ({data}) => {
    if (worker !== w) return;
    if (data.error) return error();
    const state = history.at(-1);
    if (data.played) {
      state.board = data.played;
      state.revisits = data.revisits;
      render();
      // Let the player see the move and captures while the worker reads.
      replyReady = new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve, 200)));
      return;
    }
    if (data.reply !== undefined) {
      await replyReady;
      if (worker !== w || failed || state !== history.at(-1)) return;
      state.beforeReply = data.beforeReply;
      state.autoReply = data.reply;
      state.moves.push(data.reply);
    }
    busy = false;
    state.current = data.current;
    render();
  };
  history = [{moves:[], board:Array.from(puzzle.stones, c => c==='.' ? null : {color:c})}];
  if (location.protocol==='http:' || location.protocol==='https:') {
    window.history.replaceState(null,'','#'+puzzle.id);
  }
  busy = true;
  failed = false;
  render();
  w.postMessage({sgf:puzzle.sgf, plan:puzzle.plan, moves:[]});
}

function error() {
  busy = false;
  failed = true;
  render();
}

function play(move) {
  const state = history.at(-1);
  const current = editingReply ? state.beforeReply : state.current;
  if (busy || failed || !current?.best.length || !current.legal.includes(move)) return;
  let next;
  if (editingReply) {
    editingReply = false;
    if (state.moves.at(-1) === move) return render();
    // Replace just the opponent's ply, preserving the player's grade and undo unit.
    next = [...state.moves.slice(0,-1), move];
    state.moves = next;
    state.board = current.board;
    state.revisits = current.revisits;
    state.current = undefined;
  } else {
    next = [...state.moves, move];
    const wrong = state.wrong || !current.best.includes(move);
    history.push({moves:next,board:current.board,wrong,revisits:current.revisits});
  }
  busy = true;
  render();
  worker.postMessage({moves:next, afterMistake:!!history.at(-1).wrong});
}

function showResources(events = []) {
  for (const kind of ['pass','ko']) {
    const lamp = el(kind+'-lamp');
    const off = events.some(e => e.reason===kind+'_exhausted');
    lamp.classList.toggle('off', off);
    const label = lamp.textContent+(off ? t(' 枯渇',' depleted') : t(' あり',' available'));
    if (lamp.getAttribute('aria-label')!==label) lamp.setAttribute('aria-label',label);
  }
}

function verdict(current, solved, variation) {
  const judge = variation ? '' : solved ? t('正解 ','Correct · ') : t('不正解 ','Incorrect · ');
  const text = judge+outcome(current.value[0]);
  const event = current.revisits?.at(-1);
  // Resource exhaustion alone does not end the game.
  if (!event || event.reason==='pass_exhausted' || event.reason==='ko_exhausted') return text;
  const earlier = event.first_seen_at ? event.first_seen_at+'手目' : '初期局面';
  const back = event.first_seen_at ? 'after move '+event.first_seen_at : 'at the start';
  const line = text+t('（'+earlier+'再訪）',' (repeat of position '+back+')');
  const n = event.balance;
  // In the corner collection Black always defends, even on White's turn.
  if (event.reason==='pass_balance') {
    return line+'\n'+t((n>0?'黒':'白')+'が'+Math.abs(n)+'回多くパスしました。',
      (n>0?'Black':'White')+' passed '+Math.abs(n)+' more time'+(Math.abs(n)===1?'':'s')+'.');
  }
  if (event.reason==='ko_balance') {
    return line+'\n'+t((n>0?'白':'黒')+'がコウ材を'+Math.abs(n)+'個多く使いました。',
      (n>0?'White':'Black')+' used '+Math.abs(n)+' more ko threat'+(Math.abs(n)===1?'':'s')+'.');
  }
  return line;
}

function render(showHints=false) {
  const state = history.at(-1);
  const {wrong,board} = state;
  const current = editingReply ? state.beforeReply : state.current;
  const moves = editingReply ? state.moves.slice(0,-1) : state.moves;
  const white = editingReply ? puzzle.turn==='B' : puzzle.turn==='W';
  el('turn').textContent = t((white ? '白' : '黒')+(editingReply ? 'の応手' : '先'),
    (white ? 'White' : 'Black')+(editingReply ? ' reply' : ' first'));
  el('turn').classList.toggle('white', white);
  el('play').classList.toggle('editing', editingReply);
  const ended = !!current && !current.best.length;
  const variation = ended && history.some(s => s.beforeReply && s.moves.at(-1) !== s.autoReply);
  const graded = ended && !failed && !variation;
  const solved = graded && !wrong;
  const active = !!current && !busy && !failed && !ended;
  el('move-count').textContent = t(moves.length ? moves.length+'手目' : '0手','Move '+moves.length);
  if (solved) {
    solvedIds.add(puzzle.id);
    el('pick').options[index].text=numberLabel(index);
  }
  el('board').replaceChildren();
  for (let n=0;n<span*rows;n++) {
    const x=n%span, y=Math.floor(n/span), m=String.fromCharCode(97+x,97+y);
    const stone=(current?.board ?? board)[9*y+x]?.color;
    const b=document.createElement('button');
    b.className=stone ?? '';
    if (!x) b.classList.add('left');
    if (!y) b.classList.add('top');
    if (stone && m===moves.at(-1)) b.classList.add('last');
    b.disabled=!active || !current.legal.includes(m);
    if (showHints && current.best.includes(m)) b.classList.add('hint');
    b.setAttribute('aria-label',point(m));
    b.onclick=()=>play(m);
    el('board').append(b);
  }
  const passNote = moves.at(-1) === null ? t('パス','Pass') : '';
  if (el('pass-note').textContent !== passNote) el('pass-note').textContent = passNote;
  showResources(current ? current.revisits : history.at(-1).revisits);
  const msg=el('msg');
  msg.className=variation ? 'variation' : graded && wrong ? 'bad' : '';
  msg.textContent=ended && !failed ? verdict(current, solved, variation) : '';
  el('ko-hint').hidden = !(graded && wrong && current.betterKo);
  showKoDetails(ended && !failed ? current.value : null);
  el('result').textContent=failed ? t('計算を完了できませんでした。最初からやり直してください。','Calculation failed. Please restart the problem.') : '';
  el('pass').disabled=!active || !current.legal.includes(null);
  el('pass').classList.toggle('hint', showHints && current.best.includes(null));
  el('hint').hidden=ended;
  el('hint').disabled=!active;
  el('reply').hidden=editingReply || !state.beforeReply;
  el('reply').disabled=busy || failed;
  el('cancel').hidden=!editingReply;
  el('auto').hidden=!editingReply || state.moves.at(-1)===state.autoReply;
  el('undo').hidden=el('reset').hidden=editingReply;
  el('undo').disabled=busy || failed || history.length<2;
  el('again').hidden=!ended;
}
puzzles.forEach((_,j)=>el('pick').add(new Option(numberLabel(j),j)));
el('prev').onclick=()=>select(index-1);
el('next').onclick=el('again').onclick=()=>select(index+1);
el('reset').onclick=()=>select(index);
el('pick').onchange=()=>select(el('pick').selectedIndex);
el('pass').onclick=()=>play(null);
el('reply').onclick=()=>{editingReply=true;render()};
el('cancel').onclick=()=>{editingReply=false;render()};
el('auto').onclick=()=>play(history.at(-1).autoReply);
el('undo').onclick=()=>{history.pop();render()};
el('hint').onclick=()=>render(true);
el('show-rules').onclick=()=>{
  const dialog=el('rule-dialog');
  dialog.showModal();
  dialog.querySelector('.rules').scrollTop=0;
};
document.addEventListener('golver-language',()=>{
  puzzles.forEach((_,j)=>el('pick').options[j].text=numberLabel(j));
  render();
});
function openHash() {
  const hash=location.hash.slice(1);
  const id=puzzles.findIndex(p=>p.id===hash);
  const n=Number(hash);
  select(id>=0 ? id : Number.isInteger(n) && n>=1 && n<=puzzles.length ? n-1 : 0);
}
window.addEventListener('hashchange',openHash);
openHash();
