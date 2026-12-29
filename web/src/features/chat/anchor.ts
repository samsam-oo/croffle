/** An entry and its position in the scrollable content, in pixels. */
export interface Anchor {
  readonly key: string;
  readonly offset: number;
}

/** Entries remembered from the top of the view, in case the first is replaced. */
const COUNT = 4;

/** Where `entry` is laid out in the window, wherever a glide draws it. */
function placeOf(entry: Element): number {
  const { transform } = getComputedStyle(entry);
  const drawnBy = transform.startsWith("matrix")
    ? new DOMMatrixReadOnly(transform).m42
    : 0;
  return entry.getBoundingClientRect().top - drawnBy;
}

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
  const origin = top - scroller.scrollTop;
  const anchors: Anchor[] = [];
  for (let index = low; index < Math.min(count, low + COUNT); index += 1) {
    const entry = entries.item(index);
    const key = keys[index];
    if (entry !== null && key !== undefined) {
      anchors.push({ key, offset: placeOf(entry) - origin });
    }
  }
  return anchors;
}

/** How far down in the content the first anchor still there moved. */
export function anchorShift(
  scroller: HTMLElement,
  entries: HTMLCollection,
  keys: readonly string[],
  anchors: readonly Anchor[],
): number {
  for (const anchor of anchors) {
    const index = keys.indexOf(anchor.key);
    const entry = index === -1 ? null : entries.item(index);
    if (entry !== null) {
      const origin = scroller.getBoundingClientRect().top - scroller.scrollTop;
      const shift = placeOf(entry) - origin - anchor.offset;
      return Math.abs(shift) >= 0.5 ? shift : 0;
    }
  }
  return 0;
}

/**
 * Apply only the distance the entry moved in the content. Its position in
 * the viewport also includes any scrolling since the last scroll event;
 * that belongs to the reader, even while a page or a resize is settling.
 */
export function restoreAnchors(
  scroller: HTMLElement,
  entries: HTMLCollection,
  keys: readonly string[],
  anchors: readonly Anchor[],
): void {
  const shift = anchorShift(scroller, entries, keys, anchors);
  if (shift !== 0) {
    scroller.scrollTop += shift;
  }
}
