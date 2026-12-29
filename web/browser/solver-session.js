// Foreground moves and cancellable analysis each own one worker. A cancelled
// search must never terminate the worker replaying the user's next move.
export class SolverWorker {
  #worker = null;

  get() {
    if (!this.#worker) {
      const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
      worker.addEventListener('error', () => this.discard(worker), { once: true });
      this.#worker = worker;
    }
    return this.#worker;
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

  discard(worker = this.#worker) {
    if (!worker || worker !== this.#worker) return;
    worker.terminate();
    this.#worker = null;
  }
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
