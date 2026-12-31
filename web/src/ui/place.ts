/** A viewport rectangle to open a popup from: a pointer or an element. */
export interface Anchor {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

/** Distance kept from the viewport edges and the insets beside them, in px. */
const EDGE = 8;

/** Where a popup stands by its anchor, before it has to give way. */
export interface Placement {
  /** Below the anchor by default. */
  readonly side?: "below" | "above";
  /** In line with the anchor's start, by default, its middle or its end. */
  readonly align?: "start" | "center" | "end";
  /** Room between the two, in px; none by default. */
  readonly gap?: number;
}

/** The part of the viewport a popup may take, in px. */
export interface Room {
  readonly start: number;
  readonly ceiling: number;
  readonly end: number;
  readonly floor: number;
}

/**
 * The visible viewport: the part of the layout viewport on screen, above an
 * iOS keyboard and within a pinch zoom (the whole window without the Visual
 * Viewport API), less the notch and the home indicator, which the placed-popup
 * slot rule in tokens.css hands over as the `scroll-margin` of `popup`, and
 * less a margin.
 */
export function roomFor(popup: HTMLElement): Room {
  // `visualViewport` is undefined, despite its type, without the API.
  const { offsetLeft, offsetTop, width, height } = window.visualViewport ?? {
    offsetLeft: 0,
    offsetTop: 0,
    width: window.innerWidth,
    height: window.innerHeight,
  };
  const inset = getComputedStyle(popup);
  const px = (length: string) => Number.parseFloat(length) || 0;
  return {
    start: offsetLeft + px(inset.scrollMarginLeft) + EDGE,
    ceiling: offsetTop + px(inset.scrollMarginTop) + EDGE,
    end: offsetLeft + width - px(inset.scrollMarginRight) - EDGE,
    floor: offsetTop + height - px(inset.scrollMarginBottom) - EDGE,
  };
}

/**
 * Places a fixed popup by `anchor`, flipping where it would overflow the
 * visible viewport (`roomFor`). Pointer coordinates have no token, so the
 * offsets go out in px in the CSS variables `--popup-x`/`--popup-y`, read by
 * the placed-popup slot rule in tokens.css. Typed `attr()` would not do: not
 * every browser engine supports it. Returns the side it took.
 */
export function place(
  popup: HTMLElement,
  anchor: Anchor,
  { side = "below", align = "start", gap = 0 }: Placement = {},
): "below" | "above" {
  const { start, ceiling, end, floor } = roomFor(popup);
  const { offsetWidth: w, offsetHeight: h } = popup;
  const fromStart = anchor.left;
  const fromEnd = anchor.right - w;
  const left =
    align === "center"
      ? (anchor.left + anchor.right - w) / 2
      : align === "end"
        ? fromEnd < start
          ? fromStart
          : fromEnd
        : fromStart + w > end
          ? fromEnd
          : fromStart;
  const over = anchor.top - gap - h;
  const under = anchor.bottom + gap;
  const took =
    side === "above"
      ? over < ceiling
        ? "below"
        : "above"
      : under + h > floor
        ? "above"
        : "below";
  const x = Math.max(start, Math.min(left, end - w));
  const y = Math.max(
    ceiling,
    Math.min(took === "above" ? over : under, floor - h),
  );
  popup.style.setProperty("--popup-x", `${String(x)}px`);
  popup.style.setProperty("--popup-y", `${String(y)}px`);
  return took;
}
