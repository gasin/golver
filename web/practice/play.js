const el = id => document.getElementById(id);
const announce = bindNotice(el('practice-notice'));
const solvedIds = new Set();
const numberLabel = (i, compact = false) =>
  (solvedIds.has(puzzles[i].id) ? '✓ ' : '') + t('第'+(i+1)+'問', (compact ? '#' : 'Problem ')+(i+1));

let worker, index, puzzle, history, busy, failed, editingReply;
let analysis, updateShare, nextAnalysisId = 0;
const line = () => analysis?.line ?? history;
const visibleMoves = state => editingReply ? state.moves.slice(0,-1) : state.moves;
el('mobile-home').hidden = !site;
bindMobileLayout({
  picker: custom ? null : 'pick',
  menu: [...(site ? ['share'] : []), 'language', 'show-help'],
  placements: custom ? [] : [['prev', 'mobile-prev'], ['next', 'mobile-next']],
});

bindAnalysisDetails();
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

function showVerdictDetails(current) {
  const value = current?.value;
  const ruling = current?.revisits?.at(-1)?.ruling;
  const ko = value?.[0] === 'Ko' ? value.slice(1) : null;
  details.hidden = !ko && !ruling;
  renderKoTable(details.querySelector('table'), ko, defender, ruling ?? null);
  renderRuling(details.querySelector('.ruling'), ruling, ko);
}

function select(n, shared) {
  announce('');
  stopWorker();
  analysis = null;
  index = (n + puzzles.length) % puzzles.length;
  puzzle = puzzles[index];
  el('pick').selectedIndex = index;
  editingReply = false;
  history = [{moves:[], board:Array.from(puzzle.stones, c => c==='.' ? null : {color:c})}];
  if (!shared && !custom && location.protocol.startsWith('http')) {
    window.history.replaceState(null,'','#'+puzzle.id);
  }
  busy = true;
  failed = false;
  render();
  const restore = shared && (shared.analysis ? 'analysis' : 'practice');
  requestPosition({moves:shared?.moves ?? [], restore});
}

function stopWorker() {
  worker?.terminate();
  worker = null;
}

function requestPosition(request) {
  if (!worker) {
    worker = createWorker();
    request = {...request, specVersion:rulesVersion, sgf:puzzle.sgf, setup:puzzle.setup, plan:puzzle.plan,
      initialValue:history[0].current?.value};
  }
  worker.postMessage(request);
}

function createWorker() {
  const w = new Worker('../../v3/practice/worker.js', {type:'module'});
  w.onmessageerror = w.onerror = () => { if (worker === w) error(); };
  let replyReady;
  w.onmessage = async ({data}) => {
    // A trial move may finish after returning to practice or starting a new line.
    if (worker !== w || data.analysis !== analysis?.id) return;
    if (data.error) return error(data.error);
    if (data.restored) {
      const restored = data.restored;
      if (data.restore === 'analysis') {
        analysis = {id: ++nextAnalysisId, line: restored.line, editingReply: false};
      } else {
        history = restored.line;
        editingReply = restored.editingReply;
      }
      busy = false;
      showPosition();
      return;
    }
    const state = line().at(-1);
    if (data.played) {
      state.board = data.played;
      state.targets = data.targets;
      render();
      // Let the player see the move and captures while the worker reads.
      replyReady = new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve, 200)));
      return;
    }
    if (data.reply !== undefined) {
      await replyReady;
      if (worker !== w || failed || state !== line().at(-1)) return;
      state.beforeReply = data.beforeReply;
      state.autoReply = data.reply;
      state.moves.push(data.reply);
    }
    busy = false;
    state.current = data.current;
    // Wasm linear memory cannot shrink below its stop threshold. Keep the
    // result and start the next request with a fresh instance.
    if (state.current.incomplete) stopWorker();
    render();
  };
  return w;
}

function error(reason) {
  // A stopped worker cannot process Reset. requestPosition restores the setup on retry.
  stopWorker();
  busy = false;
  failed = true;
  announce(reason === 'version'
    ? t('問題とソルバのバージョンが異なります。ページを再読み込みしてください。', 'The problem and solver versions differ. Reload the page.')
    : t('計算を完了できませんでした。最初からやり直してください。','Calculation failed. Please restart the problem.'), true);
  render();
}

function play(move) {
  const state = line().at(-1);
  const current = editingReply ? state.beforeReply : state.current;
  if (busy || failed || !current?.legal.includes(move)) return;
  let next;
  if (editingReply) {
    editingReply = false;
    if (state.moves.at(-1) === move) return render();
    // Replace just the opponent's ply, preserving the player's grade and undo unit.
    next = [...state.moves.slice(0,-1), move];
    state.moves = next;
    state.board = current.board;
    state.targets = current.targets;
    state.current = undefined;
  } else {
    next = [...state.moves, move];
    const wrong = !analysis && (state.wrong || !current.best.includes(move));
    line().push({moves:next,board:current.board,targets:current.targets,wrong});
  }
  busy = true;
  render();
  requestPosition({moves:next,afterMistake:line().at(-1).wrong,analysis:analysis?.id});
}

function verdict(current, solved, variation) {
  const judge = variation ? '' : solved ? t('正解 ','Correct · ') : t('不正解 ','Incorrect · ');
  const text = judge+outcome(current.value[0]);
  const event = current.revisits?.at(-1);
  if (!event) return text;
  if (event.ruling) return text + t('（万年判定）', ' (pass loop ruling)');
  const earlier = event.first_seen_at ? event.first_seen_at+'手目' : '初期局面';
  const back = event.first_seen_at ? 'after move '+event.first_seen_at : 'at the start';
  const line = text+t('（'+earlier+'再訪）',' (repeat of position '+back+')');
  const n = event.balance;
  const black = defender === 'B' ? n : -n;
  if (event.reason==='pass_balance') {
    return line+'\n'+t((black>0?'黒':'白')+'が'+Math.abs(n)+'回多くパスしました。',
      (black>0?'Black':'White')+' passed '+Math.abs(n)+' more time'+(Math.abs(n)===1?'':'s')+'.');
  }
  if (event.reason==='ko_balance') {
    return line+'\n'+t((black>0?'白':'黒')+'がコウ材を'+Math.abs(n)+'個多く使いました。',
      (black>0?'White':'Black')+' used '+Math.abs(n)+' more ko threat'+(Math.abs(n)===1?'':'s')+'.');
  }
  return line;
}

function renderStatus(current, moves, white) {
  const turn = el('turn');
  const status = analysis && current?.initial ? current.value[0] : null;
  const marks = status ? current.marks : null;
  const note = el('solve-note');
  const settled = !!status && !current.legal.length;
  el('play').classList.toggle('analyzing', !!analysis);
  el('practice-count').hidden = !!analysis;
  if (analysis) {
    renderTurn(turn, white ? 'W' : 'B', moves, settled);
  } else {
    turn.dataset.color = white ? 'W' : 'B';
    turn.textContent = t((white ? '白' : '黒')+(editingReply ? 'の応手' : '先'),
      (white ? 'White' : 'Black')+(editingReply ? ' reply' : ' first'));
  }
  renderResult(analysis && busy ? 'Analyzing' : status);
  const settledKo = settled && status === 'Ko' ? current.value.slice(1) : null;
  const ruling = settled ? current.revisits?.at(-1)?.ruling : null;
  renderValues(size, status ? current.initial : [], marks, settledKo, ruling, defender);
  const incomplete = status && current.incomplete;
  note.hidden = !incomplete && (!settled || !!settledKo || !!ruling);
  note.classList.toggle('settled', settled);
  note.textContent = incomplete
    ? t('探索上限に達したため、一部の手の評価は未確定です。', 'Search limit reached. Some moves remain unevaluated.')
    : note.hidden ? '' : settledMessage();
  return marks;
}

let answerVisible = false;
function render(showAnswer=false) {
  showAnswer = showAnswer && !analysis;
  answerVisible = showAnswer;
  const state = line().at(-1);
  const {wrong,board} = state;
  const current = editingReply ? state.beforeReply : state.current;
  const moves = visibleMoves(state);
  const opponent = analysis ? moves.length%2===1 : editingReply;
  const white = opponent ? puzzle.turn==='B' : puzzle.turn==='W';
  const marks = renderStatus(current, moves, white);
  const practiceTab = el('active-practice'), analysisTab = el('open-analysis');
  practiceTab.disabled = !analysis;
  analysisTab.disabled = !!analysis || busy || failed;
  updateShare?.(busy || failed, moves.length);
  if (analysis) el('share').setAttribute('aria-haspopup','dialog');
  else el('share').removeAttribute('aria-haspopup');
  (analysis ? analysisTab : practiceTab).setAttribute('aria-current','page');
  (analysis ? practiceTab : analysisTab).removeAttribute('aria-current');
  el('play').classList.toggle('editing', editingReply);
  const ended = !!current && !current.legal.length;
  const variation = !analysis && ended && history.some(s => s.beforeReply && s.moves.at(-1) !== s.autoReply);
  const graded = !analysis && ended && moves.length > 0 && !failed && !variation;
  const solved = graded && !wrong;
  const active = !!current && !busy && !failed && !ended;
  el('move-count').textContent = t(moves.length ? moves.length+'手目' : '0手','Move '+moves.length);
  if (solved && !custom) {
    solvedIds.add(puzzle.id);
    el('pick').options[index].text=numberLabel(index);
  }
  const heading = document.querySelector('.collection-heading h2').textContent;
  el('mobile-title').textContent = custom ? customTitle || heading : numberLabel(index, true);
  const targets = custom ? current?.targets ?? state.targets ?? puzzle.setup.targets : [];
  el('board').replaceChildren();
  for (let n=0;n<span*rows;n++) {
    const x=n%span, y=Math.floor(n/span), m=String.fromCharCode(97+x,97+y);
    const stone=(current?.board ?? board)[size*y+x]?.color;
    const b=document.createElement('button');
    b.className='point';
    const outside = custom ? !puzzle.move_points.includes(m) : x === span - 1 || y === rows - 1;
    if ((analysis || custom) && outside) b.classList.add('outside');
    if (stone) addMark(b, stone==='B' ? 'stone black' : 'stone white');
    const isTarget = targets.includes(m) && stone === defender;
    if (isTarget) addMark(b, 'target');
    if (stone && m===moves.at(-1)) addMark(b, 'last-move');
    b.disabled=!active || !current.legal.includes(m);
    if (showAnswer && current.best.includes(m)) addMark(b, 'answer');
    const evaluation = marks?.get(m);
    if (evaluation) markMove(b, evaluation);
    const labels = [boardCoordinate(m, size)];
    if (stone) labels.push(t(stoneColor(stone) + '石', stoneColor(stone) + ' stone'));
    if (isTarget) labels.push(t('対象石', 'Target'));
    if (showAnswer && current.best.includes(m)) labels.push(t('答え', 'Answer'));
    if (evaluation) labels.push(evaluationName(evaluation));
    b.setAttribute('aria-label', labels.join(t('、', ', ')));
    b.onclick=()=>play(m);
    el('board').append(b);
  }
  const passNote = moves.at(-1) === null ? t('パス','Pass') : '';
  if (el('pass-note').textContent !== passNote) el('pass-note').textContent = passNote;
  const msg=el('msg');
  msg.className=variation ? 'variation' : graded && wrong ? 'bad' : '';
  msg.textContent=!analysis && ended && !failed ? verdict(current, solved, !graded) : '';
  el('ko-hint').hidden = !(graded && wrong && current.betterKo);
  showVerdictDetails(!analysis && ended && !failed ? current : null);
  el('pass').hidden=ended || failed || (active && !current.legal.includes(null));
  el('pass').disabled=!active || el('pass').hidden;
  markPass(el('pass'), marks?.get('pass'), showAnswer && current.best.includes(null));
  el('controls').hidden=!!analysis;
  el('answer').hidden=ended;
  el('answer').disabled=!active;
  el('reply').hidden=editingReply || !state.beforeReply;
  el('reply').disabled=busy || failed;
  el('cancel').hidden=!editingReply;
  el('auto').hidden=!editingReply || state.moves.at(-1)===state.autoReply;
  el('history-controls').hidden=editingReply;
  el('undo').disabled=busy || failed || line().length<2;
  // Allow restarting after a worker failure, even at the initial position.
  el('reset').disabled=!failed && line().length<2;
  el('again').hidden=!!analysis || custom || !ended;
  if (customTitle) document.querySelector('.collection-heading h2').textContent = customTitle;
}
puzzles.forEach((_,j)=>el('pick').add(new Option(numberLabel(j),j)));
el('prev').onclick=()=>select(index-1);
el('next').onclick=el('again').onclick=()=>select(index+1);
// Practice may only have a ranked reply table. Evaluate the displayed
// position on demand, keeping the practice history and its grading intact.
function showPosition() {
  const state = line().at(-1);
  if (analysis && !state.current.initial) {
    busy = true;
    requestPosition({moves: state.moves, analysis: analysis.id});
  }
  render();
}

el('open-analysis').onclick=()=>{
  announce('');
  analysis = { id: ++nextAnalysisId, line: analysisLine(history, editingReply), editingReply };
  editingReply = false;
  showPosition();
};
el('active-practice').onclick=()=>{
  announce('');
  // Analysis links have no graded history. Start practice at the root.
  if (!history[0].current) return select(index);
  if (busy) stopWorker();
  editingReply = analysis.editingReply;
  analysis = null;
  busy = failed = false;
  render();
};
el('reset').onclick=()=>{
  if (!analysis) return select(index);
  announce('');
  if (busy) stopWorker();
  analysis.id = ++nextAnalysisId;
  analysis.line.length = 1;
  busy = failed = false;
  showPosition();
};
el('pick').onchange=()=>select(el('pick').selectedIndex);
el('pass').onclick=()=>play(null);
el('reply').onclick=()=>{editingReply=true;render()};
el('cancel').onclick=()=>{editingReply=false;render()};
el('auto').onclick=()=>play(history.at(-1).autoReply);
el('undo').onclick=()=>{line().pop();showPosition()};
el('answer').onclick=()=>render(true);
document.addEventListener('golver-language',()=>{
  announce('');
  if (!custom) puzzles.forEach((_,j)=>el('pick').options[j].text=numberLabel(j));
  if (!puzzle) return;
  render(answerVisible);
});
async function openRetired({sgf, id}, moves = []) {
  const {problemUrl} = await import('../../v3/problem.js');
  const url = new URL(await problemUrl(new URL('../../solver/', location.href), {sgf, title:id, moves}));
  url.search = location.search;
  location.replace(url);
}

function openHash() {
  if (site && location.hash.startsWith('#v1=')) return location.reload();
  const hash=location.hash.slice(1);
  const previous = retired.find(p => p.id === hash);
  if (previous) return openRetired(previous);
  const id=puzzles.findIndex(p=>p.id===hash);
  const n=Number(hash);
  select(id>=0 ? id : Number.isInteger(n) && n>=1 && n<=puzzles.length ? n-1 : 0);
}
async function startPractice() {
  let shared;
  // The offline, single-file collection does not support sharing.
  if (site) {
    const {readLink} = await import('../../v3/problem.js');
    const {bindShare} = await import('../../v3/transfer.js');
    if (custom || location.hash.startsWith('#v1=')) shared = await readLink(location.hash, [...puzzles, ...retired]);
    const previous = shared && retired.find(p => p.sgf === shared.sgf);
    if (previous) return openRetired(previous, shared.moves);
    if (custom) {
      document.querySelector('.pager').hidden = true;
      document.querySelector('section').hidden = true;
      const {setup,sgf,title} = shared;
      if (setup.move_points === null) throw new Error('Missing area');
      customTitle = title;
      size = span = rows = setup.size;
      const target = setup.targets[0];
      const stones = setup.board.map(p=>p?.color ?? '.').join('');
      defender = stones[(target.charCodeAt(1)-97)*size+target.charCodeAt(0)-97];
      puzzles.push({id:'custom',sgf,title,setup,stones,turn:setup.turn,move_points:setup.move_points});
      document.querySelector('section').hidden = false;
    }
    updateShare = bindShare({
      directLink: () => !analysis,
      snapshot: () => ({
        sgf: puzzle.sgf, turn: puzzle.turn,
        title: custom ? customTitle : document.querySelector('.collection-heading h2').textContent+' #'+(index+1),
        moves: visibleMoves(line().at(-1)).slice(), analysis: !!analysis,
      }),
      announce,
      async run(action, fallback) {
        try { await action(); }
        catch { announce(fallback(), true); }
      },
    });
  }
  el('share').hidden = !site;
  el('practice-modes').hidden = false;
  renderBoardCoordinates(size, span, rows);
  el('board-frame').hidden = false;
  window.addEventListener('hashchange', custom ? () => location.reload() : openHash);
  if (shared) {
    const n = puzzles.findIndex(p => p.sgf === shared.sgf);
    if (n < 0) throw new Error('Problem not found');
    select(n, shared);
  } else {
    openHash();
  }
}
startPractice().catch(()=>{
  announce(t('問題を開けませんでした。リンクを確認してください。','Could not open this problem. Check the link.'), true);
});
