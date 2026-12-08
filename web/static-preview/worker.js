import init, {
  allocation_failed, preview_continuation, preview_initial_values, preview_setup,
  preview_sgf, preview_value_line, set_memory_stop,
} from './wasm/tsumego_wasm.js';

const pagesPerMiB = 16;
const bytesPerPage = 65_536;
let ready;
let memory;
let memoryLimit;
let stopPages;

async function initialize(requestedLimit) {
  memoryLimit = [128, 256, 512, 1024, 2048].includes(requestedLimit) ? requestedLimit : 256;
  // Leave headroom for growing search tables and serializing the result.
  stopPages = Math.floor(memoryLimit * pagesPerMiB * 0.85);
  // The linker reserves 34 MiB for the stack and static data.
  memory = new WebAssembly.Memory({ initial: 34 * pagesPerMiB, maximum: memoryLimit * pagesPerMiB });
  await init({ memory });
  set_memory_stop(stopPages);
}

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
  let initialized = false;
  try {
    ready ??= initialize(data.memoryLimit).catch(() => {
      ready = undefined;
      throw new Error('ソルバを読み込めませんでした。もう一度お試しください。');
    });
    await ready;
    initialized = true;
    const result = JSON.parse(preview(data));
    if (result.search_work) {
      const missingDetails = data.solveMode === 'initial-values' ? !result.initial : !result.trace;
      result.search_work.memory_limit_mib = memoryLimit;
      result.search_work.memory_limited = missingDetails && memory.buffer.byteLength >= stopPages * bytesPerPage;
    }
    self.postMessage({ id: data.id, preview: result });
  } catch (error) {
    if (initialized && error instanceof WebAssembly.RuntimeError && allocation_failed()) {
      self.postMessage({ id: data.id, memoryLimit, error: 'メモリ上限に達しました。' });
    } else {
      self.postMessage({ id: data.id, error: String(error) });
    }
  }
};
