/** A viewport rectangle to open a popup from: a pointer or an element. */
export interface Anchor {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

/** Distance kept from the viewport edges, in px. */
const EDGE = 8;
/** Gap between an `above` popup and its anchor, in px (spacing 2). */
const GAP = 8;

/**
 * Places a fixed popup after and below `anchor`, or with `above` a small gap
 * over it, flipping where it would overflow the visible viewport: the part
 * of the layout viewport on screen, above an iOS keyboard and within a pinch
 * zoom (the whole window without the Visual Viewport API). Pointer
 * coordinates have no token, so the offsets go out in px in the CSS variables
 * `--popup-x`/`--popup-y`, read by the placed-popup slot rule in tokens.css.
 * Typed `attr()` would not do: not every browser engine supports it.
 */
export function place(popup: HTMLElement, anchor: Anchor, above = false) {
  // `visualViewport` is undefined, despite its type, without the API.
  const {
    offsetLeft: start,
    offsetTop: ceiling,
    width,
    height,
  } = window.visualViewport ?? {
    offsetLeft: 0,
    offsetTop: 0,
    width: window.innerWidth,
    height: window.innerHeight,
  };
  const end = start + width;
  const floor = ceiling + height;
  const { offsetWidth: w, offsetHeight: h } = popup;
  const left = anchor.left + w > end - EDGE ? anchor.right - w : anchor.left;
  const top = above
    ? anchor.top - h - GAP < ceiling + EDGE
      ? anchor.bottom + GAP
      : anchor.top - h - GAP
    : anchor.bottom + h > floor - EDGE
      ? anchor.top - h
      : anchor.bottom;
  const x = Math.max(start + EDGE, Math.min(left, end - w - EDGE));
  const y = Math.max(ceiling + EDGE, Math.min(top, floor - h - EDGE));
  popup.style.setProperty("--popup-x", `${String(x)}px`);
  popup.style.setProperty("--popup-y", `${String(y)}px`);
}
