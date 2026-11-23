import init, { preview_sgf } from './wasm/tsumego_wasm.js';

const ready = init();

self.onmessage = async ({ data }) => {
  try {
    await ready;
    const result = preview_sgf(data.sgf, data.points, data.calculate);
    self.postMessage({ id: data.id, preview: JSON.parse(result) });
  } catch (error) {
    self.postMessage({ id: data.id, error: String(error) });
  }
};
