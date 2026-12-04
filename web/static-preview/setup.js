// The search uses move-point indices when choosing between equal lines.
export function editorSetup({ size, board, turn, target, targets, move_points }, points = move_points) {
  return { size, board, turn, target, targets, move_points: points === null ? null : [...points].sort() };
}
