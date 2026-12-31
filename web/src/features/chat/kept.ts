/**
 * What is derived from the log and the chat tree is built anew for each
 * event, mostly with the same content. These keep the earlier object where it
 * reads the same, so memoized rows and hooks see only what changed. What they
 * return always equals what they are given, whatever they were given before.
 */

/** Whether two lists hold the very same elements in the same order. */
export function sameElements(
  a: readonly unknown[],
  b: readonly unknown[],
): boolean {
  return (
    a === b ||
    (a.length === b.length && a.every((element, at) => element === b[at]))
  );
}

/** Whether two values read the same: primitives, or plain data of them. */
export function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) {
    return true;
  }
  if (
    typeof a !== "object" ||
    typeof b !== "object" ||
    a === null ||
    b === null ||
    Object.getPrototypeOf(a) !== Object.getPrototypeOf(b)
  ) {
    return false;
  }
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((entry, at) => same(entry, b[at]));
  }
  if (a instanceof Set && b instanceof Set) {
    return a.size === b.size && [...a].every((entry) => b.has(entry));
  }
  if (a instanceof Map && b instanceof Map) {
    if (a.size !== b.size) {
      return false;
    }
    for (const [key, value] of a) {
      if (!b.has(key) || !same(value, b.get(key))) {
        return false;
      }
    }
    return true;
  }
  const entries = Object.entries(a);
  const other = b as Readonly<Record<string, unknown>>;
  return (
    entries.length === Object.keys(b).length &&
    entries.every(
      ([key, value]) => Object.hasOwn(other, key) && same(value, other[key]),
    )
  );
}

/** One value, the same object for as long as it reads the same. */
export class Kept<T> {
  #last: T | undefined;

  of(next: T): T {
    if (this.#last !== undefined && same(this.#last, next)) {
      return this.#last;
    }
    this.#last = next;
    return next;
  }
}

/**
 * A list of keyed items, each the same object for as long as it reads the
 * same, wherever it moves; and the same list while all of them are.
 */
export class KeptList<T> {
  #last: readonly T[] = [];
  readonly #keyOf: (item: T) => string;

  constructor(keyOf: (item: T) => string) {
    this.#keyOf = keyOf;
  }

  of(next: readonly T[]): readonly T[] {
    const last = this.#last;
    // Only what moved has to be looked for.
    let known: Map<string, T> | null = null;
    const list = next.map((item, at) => {
      const key = this.#keyOf(item);
      let before = last[at];
      if (before === undefined || this.#keyOf(before) !== key) {
        known ??= new Map(last.map((entry) => [this.#keyOf(entry), entry]));
        before = known.get(key);
      }
      return before !== undefined && same(before, item) ? before : item;
    });
    if (!sameElements(this.#last, list)) {
      this.#last = list;
    }
    return this.#last;
  }
}
