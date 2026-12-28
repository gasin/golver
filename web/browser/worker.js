import init, {
  allocation_failed, preview_continuation, preview_initial_values, preview_setup,
  preview_sgf, set_memory_stop, spec_version,
} from './wasm/tsumego_wasm.js';

const pagesPerMiB = 16;
const bytesPerPage = 65_536;
// Wasm memory cannot shrink. Keep at most 30 MiB beyond the initial 34 MiB.
const maxRetainedBytes = 64 * pagesPerMiB * bytesPerPage;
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
  const output = data.calculate ? (data.solveMode ?? 'initial-values') : undefined;
  const notify = output === 'initial-values'
    ? progress => self.postMessage({ id: data.id, initialValue: JSON.parse(progress) })
    : undefined;
  if (data.moves !== undefined) {
    return preview_continuation(data.setup, JSON.stringify(data.moves), output, notify);
  }
  return data.calculate ? preview_initial_values(data.setup, undefined, notify) : preview_setup(data.setup, false);
}

self.onmessage = async ({ data }) => {
  let initialized = false;
  try {
    ready ??= initialize(data.memoryLimit).catch(() => {
      ready = undefined;
      throw new Error('ソルバを読み込めませんでした。もう一度お試しください。');
    });
    await ready;
    if (data.warmup) return;
    if (data.specVersion !== spec_version()) {
      self.postMessage({id: data.id, error: 'ページを再読み込みしてください。'});
      return;
    }
    initialized = true;
    const result = JSON.parse(preview(data));
    if (result.search_work) {
      result.search_work.memory_limit_mib = memoryLimit;
      result.search_work.memory_limited = !result.initial
        && (allocation_failed() || memory.buffer.byteLength >= stopPages * bytesPerPage);
    }
    const reusable = !allocation_failed() && memory.buffer.byteLength <= maxRetainedBytes;
    self.postMessage({ id: data.id, preview: result, reusable });
  } catch (error) {
    if (data.warmup) return;
    if (initialized && error instanceof WebAssembly.RuntimeError && allocation_failed()) {
      self.postMessage({ id: data.id, memoryLimit, error: 'メモリ上限に達しました。' });
    } else {
      self.postMessage({ id: data.id, error: String(error) });
    }
  }
};
