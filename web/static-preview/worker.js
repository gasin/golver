import init, { preview_setup, preview_sgf, preview_value_line, preview_initial_values, preview_continuation } from './wasm/tsumego_wasm.js';

let ready;

function preview(data) {
  if (data.setup === undefined) return preview_sgf(data.sgf, undefined, false);
  if (data.moves !== undefined) {
    return preview_continuation(data.setup, JSON.stringify(data.moves), data.calculate ? data.solveMode : undefined);
  }
  if (!data.calculate) return preview_setup(data.setup, false);
  if (data.solveMode === 'initial-values') return preview_initial_values(data.setup);
  return preview_value_line(data.setup);
}

self.onmessage = async ({ data }) => {
  try {
    ready ??= init().catch(() => {
      ready = undefined;
      throw new Error('ソルバを読み込めませんでした。もう一度お試しください。');
    });
    await ready;
    self.postMessage({ id: data.id, preview: JSON.parse(preview(data)) });
  } catch (error) {
    self.postMessage({ id: data.id, error: String(error) });
  }
};
