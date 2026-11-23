import init, { preview_setup, preview_sgf } from './wasm/tsumego_wasm.js';

const ready = init();

self.onmessage = async ({ data }) => {
  try {
    await ready;
    const result = data.setup === undefined
      ? preview_sgf(data.sgf, undefined, false)
      : preview_setup(data.setup, data.calculate);
    self.postMessage({ id: data.id, preview: JSON.parse(result) });
  } catch (error) {
    self.postMessage({ id: data.id, error: String(error) });
  }
};
