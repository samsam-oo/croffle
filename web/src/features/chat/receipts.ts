/** How many receipt times are kept; older ones are long out of the window. */
const KEPT = 1000;

/**
 * Local receipt times of entries that arrived live. An entry keeps when it
 * first came in, even when paging takes it out of view and brings it back.
 */
export class Receipts {
  readonly #times = new Map<string, number>();

  /** When entry `key` came in; on first sight now, if it arrived `live`. */
  at(key: string, live: boolean): number | undefined {
    const time = this.#times.get(key);
    if (time !== undefined || !live) {
      return time;
    }
    const now = Date.now();
    this.#times.set(key, now);
    if (this.#times.size > KEPT) {
      for (const oldest of this.#times.keys()) {
        this.#times.delete(oldest);
        break;
      }
    }
    return now;
  }
}
