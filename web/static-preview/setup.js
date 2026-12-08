export const columnNames = 'ABCDEFGHJKLMNOPQRST';

export function boardCoordinate(point, size) {
  const column = columnNames[point.charCodeAt(0) - 97];
  const row = size - (point.charCodeAt(1) - 97);
  return `${column}${row}`;
}

export function sgfPoint(index, size) {
  return String.fromCharCode(97 + index % size, 97 + Math.floor(index / size));
}

export function connectedPoints(board, size, start) {
  const color = board[start]?.color;
  const connected = new Set([start]);
  const pending = [start];
  while (pending.length) {
    const index = pending.pop();
    const x = index % size;
    const neighbors = [
      x > 0 ? index - 1 : -1,
      x + 1 < size ? index + 1 : -1,
      index - size,
      index + size,
    ];
    for (const neighbor of neighbors) {
      if (neighbor < 0 || neighbor >= board.length || connected.has(neighbor)
        || board[neighbor]?.color !== color) continue;
      connected.add(neighbor);
      pending.push(neighbor);
    }
  }
  return Array.from(connected, index => sgfPoint(index, size));
}

// The search uses move-point indices when choosing between equal lines.
export function editorSetup({ size, board, turn, targets, move_points }, points = move_points) {
  return {
    size, turn, targets,
    board: board.map(stone => stone && { color: stone.color, fixed: false }),
    move_points: points === null ? null : [...points].sort(),
  };
}
