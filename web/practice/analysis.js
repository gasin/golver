// Practice stores one entry per exchange. Analysis needs each position
// separately, including the position before an automatic or edited reply.
export function analysisLine(history, editingReply) {
  const line = [];
  for (const { moves, current, beforeReply } of history) {
    if (beforeReply) line.push({ moves: moves.slice(0, -1), current: beforeReply });
    line.push({ moves, current });
  }
  if (editingReply) line.pop();
  return line;
}

// Restore the visible path, using the same grading and automatic replies as
// live play. Analysis keeps one position per ply, practice one per exchange.
export function replayLine(moves, analysis, read, respond) {
  const line = [{moves: [], current: read([])}];
  let editingReply = false;
  for (let i = 0; i < moves.length;) {
    const previous = line.at(-1);
    const move = moves[i++];
    if (!previous.current.legal.includes(move)) throw new Error('Illegal move');
    const prefix = moves.slice(0, i);
    const current = read(prefix);
    const state = {moves: prefix, current};
    line.push(state);
    if (analysis) continue;
    state.wrong = previous.wrong || !previous.current.best.includes(move);
    if (!current.best.length) continue;
    const auto = respond(prefix, current, state.wrong);
    // An unfinished exchange is a link shared while choosing a reply.
    editingReply = i === moves.length;
    const reply = editingReply ? auto.reply : moves[i++];
    if (!current.legal.includes(reply)) throw new Error('Illegal reply');
    state.beforeReply = current;
    state.autoReply = auto.reply;
    state.moves = [...prefix, reply];
    state.current = reply === auto.reply ? auto.current : read(state.moves);
  }
  return {line, editingReply};
}
