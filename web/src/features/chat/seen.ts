/** How many are kept; older ones are long out of the window. */
const KEPT = 1000;

/**
 * The entries that came in while the chat was open. Paging takes one out of
 * view and brings it back, which is no arrival.
 */
export class Seen {
  readonly #keys = new Set<string>();

  has(key: string): boolean {
    return this.#keys.has(key);
  }

  add(key: string): void {
    this.#keys.add(key);
    if (this.#keys.size > KEPT) {
      for (const oldest of this.#keys) {
        this.#keys.delete(oldest);
        break;
      }
    }
  }
}
