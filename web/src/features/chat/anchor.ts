/** An entry of the log and how far below the scroller's top it starts, in pixels. */
export interface Anchor {
  readonly key: string;
  readonly offset: number;
}

/** Entries remembered from the top of the view, in case the first is replaced. */
const COUNT = 4;

/**
 * The entries at the top of the scroller's view. `entries` holds one element
 * per key of `keys`, stacked top to bottom.
 */
export function captureAnchors(
  scroller: HTMLElement,
  entries: HTMLCollection,
  keys: readonly string[],
): Anchor[] {
  const top = scroller.getBoundingClientRect().top;
  const count = Math.min(entries.length, keys.length);
  // Entries are stacked in order: halving finds the first one still in view.
  let low = 0;
  let high = count;
  while (low < high) {
    const middle = (low + high) >> 1;
    const bottom = entries.item(middle)?.getBoundingClientRect().bottom ?? 0;
    if (bottom <= top) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  const anchors: Anchor[] = [];
  for (let index = low; index < Math.min(count, low + COUNT); index += 1) {
    const entry = entries.item(index);
    const key = keys[index];
    if (entry !== null && key !== undefined) {
      anchors.push({ key, offset: entry.getBoundingClientRect().top - top });
    }
  }
  return anchors;
}

/**
 * Scrolls so the first remembered entry still shown sits where it was, after
 * entries came or went above it or browser scroll anchoring moved the view.
 */
export function restoreAnchors(
  scroller: HTMLElement,
  entries: HTMLCollection,
  keys: readonly string[],
  anchors: readonly Anchor[],
): void {
  for (const anchor of anchors) {
    const index = keys.indexOf(anchor.key);
    const entry = index === -1 ? null : entries.item(index);
    if (entry !== null) {
      const shift =
        entry.getBoundingClientRect().top -
        scroller.getBoundingClientRect().top -
        anchor.offset;
      if (shift !== 0) {
        scroller.scrollTop += shift;
      }
      return;
    }
  }
}
