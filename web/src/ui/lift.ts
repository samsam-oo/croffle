import { place, roomFor, type Anchor } from "./place";

/** How much larger a lifted message or row gets, but no more than so many px. */
const GROWTH = 0.03;
const GROWTH_PX = 10;
const DROP_MS = 150;

/** What an element has from the ones around it, and its copy would miss. */
const INHERITED = [
  "color",
  "font-family",
  "font-size",
  "font-weight",
  "letter-spacing",
  "line-height",
  "text-align",
] as const;

/** The part of `element` that the panes it scrolls in let show. */
export function visiblePart(element: HTMLElement): Anchor {
  const { left, right, top, bottom } = element.getBoundingClientRect();
  let ceiling = top;
  let floor = bottom;
  for (
    let pane = element.parentElement;
    pane !== null && pane !== document.body;
    pane = pane.parentElement
  ) {
    const { overflowY, scrollPaddingTop, scrollPaddingBottom } =
      getComputedStyle(pane);
    if (overflowY === "auto" || overflowY === "scroll") {
      const box = pane.getBoundingClientRect();
      // Something floats over the edges a pane scrolls clear of.
      ceiling = Math.max(
        ceiling,
        box.top + (Number.parseFloat(scrollPaddingTop) || 0),
      );
      floor = Math.min(
        floor,
        box.bottom - (Number.parseFloat(scrollPaddingBottom) || 0),
      );
    }
  }
  return ceiling < floor
    ? { left, right, top: ceiling, bottom: floor }
    : { left, right, top, bottom };
}

/** `element` as a picture of itself: nothing in it runs, loads or is found. */
function copyOf(element: HTMLElement): HTMLElement {
  const copy = element.cloneNode(true) as HTMLElement;
  copy.inert = true;
  copy.removeAttribute("id");
  for (const named of copy.querySelectorAll("[id]")) {
    named.removeAttribute("id");
  }
  return copy;
}

/** Puts what scrolls in `copy`, such as wide code, where it is in `element`. */
function scrollAlike(element: HTMLElement, copy: HTMLElement): void {
  const copies = copy.querySelectorAll("*");
  element.querySelectorAll("*").forEach((original, index) => {
    const { scrollLeft, scrollTop } = original;
    if (scrollLeft !== 0 || scrollTop !== 0) {
      copies[index]?.scrollTo(scrollLeft, scrollTop);
    }
  });
}

/** A message lifted off the page. */
export interface Lift {
  /** Covers the page, and so gets every press beside the menu. */
  readonly stage: HTMLElement;
  /** Places message and menu again after the page moved. */
  readonly fit: () => void;
  /** Puts the message back. */
  readonly drop: () => void;
}

/** What stands over a lifted message, and how far it reaches past its end. */
export interface Over {
  readonly element: HTMLElement;
  readonly reach: number;
}

/**
 * Dims and blurs the page behind `popup`, the menu of the message `bubble`,
 * and shows a copy of the message over it, slightly larger, with the menu
 * `gap` px below or above it and in line with its `align` end. The copy takes
 * no part in the page: moving the bubble itself would change the log around
 * it. Of a message longer than half the screen, only what the page shows of it
 * is lifted. One that leaves the menu no room on either side moves up for it, and
 * one too tall for that has the menu over its lower end. With something `over`
 * the message, that is above it and the menu always below.
 */
export function liftOff(
  bubble: HTMLElement,
  popup: HTMLElement,
  align: "start" | "end",
  gap: number,
  over: Over | null = null,
): Lift {
  const stage = document.createElement("div");
  stage.dataset["slot"] = "menu-lift";
  stage.ariaHidden = "true";
  stage.className =
    "fixed inset-0 z-modal size-full max-h-none max-w-none touch-none overflow-hidden bg-transparent select-none";
  const scrim = document.createElement("div");
  scrim.className = "absolute inset-0 lift-scrim";
  const card = document.createElement("div");
  card.className = "absolute overflow-clip shadow-md lift-card";
  const copy = copyOf(bubble);
  const around = getComputedStyle(bubble.parentElement ?? bubble);
  for (const name of INHERITED) {
    card.style.setProperty(name, around.getPropertyValue(name));
  }
  const own = getComputedStyle(bubble);
  card.style.borderRadius = own.borderRadius;
  // A message without a bubble of its own needs something to stand on.
  if (own.backgroundColor.endsWith(", 0)")) {
    card.classList.add("bg-surface-raised");
  }
  card.append(copy);
  stage.append(scrim, card);
  (over?.element ?? popup).before(stage);
  if ("showPopover" in stage) {
    stage.popover = "manual";
    stage.showPopover();
    // The menu goes back above it.
    popup.hidePopover();
    popup.showPopover();
  }
  if (over !== null && "showPopover" in over.element) {
    over.element.popover = "manual";
    // Open from before, it would stay under the stage.
    if (over.element.matches(":popover-open")) {
      over.element.hidePopover();
    }
    over.element.showPopover();
  }
  bubble.dataset["lifted"] = "";

  // The browser's own menu for the same press, now that this is under it.
  stage.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    event.stopPropagation();
  });
  // A press here takes the focus from no field.
  stage.addEventListener("mousedown", (event) => {
    event.preventDefault();
  });

  const fit = () => {
    if (!bubble.isConnected) {
      return;
    }
    const whole = bubble.getBoundingClientRect();
    const { left, right, top, height } = whole;
    const room = roomFor(popup);
    const { start, end, floor } = room;
    const ceiling =
      room.ceiling + (over === null ? 0 : over.element.offsetHeight + gap);
    const part = height <= (floor - ceiling) / 2 ? whole : visiblePart(bubble);
    const upper = part.top;
    const lower = part.bottom;
    const width = right - left;
    const tall = lower - upper;
    const { style } = card;
    style.left = `${String(left)}px`;
    style.top = `${String(upper)}px`;
    style.width = `${String(width)}px`;
    style.height = `${String(tall)}px`;
    copy.style.width = `${String(width)}px`;
    copy.style.height = `${String(height)}px`;
    copy.style.maxWidth = "none";
    copy.style.marginTop = `${String(top - upper)}px`;

    const menu = popup.offsetHeight + gap;
    // Off the notch, or off a keyboard that came over it.
    let rise = Math.max(ceiling - upper, Math.min(0, floor - lower));
    let bottom = lower + rise;
    if (
      bottom + menu > floor &&
      (over !== null || upper + rise - menu < ceiling)
    ) {
      // In whole px, as rounding must not turn the menu to the other side.
      const under = Math.floor(floor - menu);
      if (under - tall >= ceiling) {
        rise = under - lower;
      }
      bottom = under;
    }
    const side = place(
      popup,
      { left, right, top: upper + rise, bottom },
      { align, gap },
    );
    if (over !== null) {
      place(
        over.element,
        {
          left: left - (align === "start" ? over.reach : 0),
          right: right + (align === "end" ? over.reach : 0),
          top: upper + rise,
          bottom,
        },
        { side: "above", align, gap },
      );
    }
    // No further than the edge of the screen, which a chat's row reaches.
    const beside = Math.max(0, align === "end" ? left - start : end - right);
    const grown =
      1 +
      Math.min(
        GROWTH,
        GROWTH_PX / Math.max(width, tall, 1),
        beside / Math.max(width, 1),
      );
    style.setProperty("--lift-scale", String(grown));
    style.setProperty("--lift-y", `${String(rise)}px`);
    // It grows away from the menu and from the edge of the screen.
    const from = `${align === "end" ? "right" : "left"} ${side === "below" ? "bottom" : "top"}`;
    style.setProperty("--lift-origin", from);
    popup.style.transformOrigin = `${align === "end" ? "right" : "left"} ${side === "below" ? "top" : "bottom"}`;
  };

  const drop = () => {
    delete bubble.dataset["lifted"];
    stage.style.pointerEvents = "none";
    if (
      typeof scrim.animate !== "function" ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      stage.remove();
      return;
    }
    const leaving = {
      duration: DROP_MS,
      easing: "cubic-bezier(0.4, 0, 1, 1)",
      fill: "forwards",
    } as const;
    card.animate({ opacity: 0, scale: 1, translate: "0 0" }, leaving);
    // Each on its own: a stage that fades as a whole blurs nothing.
    scrim.animate({ opacity: 0 }, leaving).onfinish = () => {
      stage.remove();
    };
  };

  fit();
  // Only now that it has its size does it scroll.
  scrollAlike(bubble, copy);
  return { stage, fit, drop };
}
