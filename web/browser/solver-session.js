import { validKo } from './initial-values.js';

// Foreground moves and cancellable analysis each own one worker. A cancelled
// search must never terminate the worker replaying the user's next move.
export class SolverWorker {
  #worker = null;
  #requestId = 0;
  #lifetime;

  get() {
    if (!this.#worker) {
      const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
      this.#lifetime = new AbortController();
      worker.addEventListener('error', () => this.discard(worker, new Error('Solver worker failed')), { once: true });
      this.#worker = worker;
    }
    return this.#worker;
  }

  async request(input, { signal, timeLimit = Infinity, onProgress } = {}) {
    signal?.throwIfAborted();
    const id = ++this.#requestId;
    const worker = this.get();
    const lifetime = this.#lifetime.signal;
    const timeoutMs = Math.min(timeLimit, input.calculate ? 120_000 : 30_000);
    return new Promise((resolve, reject) => {
      const cleanup = () => {
        clearTimeout(timer);
        signal?.removeEventListener('abort', abort);
        worker.removeEventListener('message', receive);
        lifetime.removeEventListener('abort', retired);
      };
      const stop = error => {
        cleanup();
        this.discard(worker);
        reject(error);
      };
      const abort = () => stop(signal.reason);
      const retired = () => {
        cleanup();
        reject(lifetime.reason);
      };
      const receive = ({ data }) => {
        if (data.id !== id) return;
        if (data.initialValue) {
          onProgress?.(data.initialValue);
          return;
        }
        cleanup();
        if (!data.reusable) this.discard(worker);
        resolve(data);
      };
      const timer = setTimeout(() => stop(new DOMException('Solver timeout', 'TimeoutError')), timeoutMs);
      signal?.addEventListener('abort', abort, { once: true });
      worker.addEventListener('message', receive);
      lifetime.addEventListener('abort', retired);
      try {
        worker.postMessage({ ...input, id });
      } catch (error) {
        stop(error);
      }
    });
  }

  warm(memoryLimit) {
    if (this.#worker) return;
    try {
      this.get().postMessage({ warmup: true, memoryLimit });
    } catch {
      // A real request can retry and report an error if loading still fails.
      this.discard();
    }
  }

  discard(worker = this.#worker, reason) {
    if (!worker || worker !== this.#worker) return;
    worker.terminate();
    this.#worker = null;
    // terminate() alone never settles outstanding requests.
    this.#lifetime.abort(reason);
  }
}

// A cached example may predate structured initial values or use a different rules version.
// In that case the caller can still recover the diagram from its SGF.
export function hasCurrentValues(preview, specVersion) {
  if (!specVersion || preview?.spec_version !== specVersion) return false;
  const valid = value => value?.result === 'Ko'
    ? validKo(value.ko)
    : (value?.result === 'Alive' || value?.result === 'Dead') && value.ko == null;
  return valid(preview) && Array.isArray(preview.initial)
    && preview.initial.every(entry => Array.isArray(entry) && valid(entry[1]));
}

// Identical stones can have different values after ko or a pair of passes.
// Use the normalized initial setup and the entire move sequence, including null.
export class VariationCache {
  #entries = new Map();

  clear() {
    this.#entries.clear();
  }

  get(setup, moves) {
    const key = JSON.stringify([setup, moves]);
    const preview = this.#entries.get(key);
    if (!preview) return;
    this.#entries.delete(key);
    this.#entries.set(key, preview);
    return structuredClone(preview);
  }

  save(setup, moves, preview) {
    if (!['Alive', 'Dead', 'Ko'].includes(preview.result) || preview.search_work?.memory_limited) return;
    if (!preview.initial && preview.legal_moves?.length !== 0) return;
    const key = JSON.stringify([setup, moves]);
    this.#entries.delete(key);
    this.#entries.set(key, structuredClone(preview));
    if (this.#entries.size > 64) this.#entries.delete(this.#entries.keys().next().value);
  }
}
