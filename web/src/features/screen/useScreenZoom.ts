import { type RefObject, useLayoutEffect, useRef } from "react";
import { flushSync } from "react-dom";

import { moveWindow } from "./dock";
import {
  carry,
  castShadow,
  comeLate,
  moves,
  roundOff,
  samePlace,
  setFor,
  type Surface,
  surfaceOf,
  undoAll,
  ZOOM,
} from "./motion";

/** What moves; each stays one element in every layout. */
interface Stage {
  /** The window, and the page in it. */
  readonly box: RefObject<HTMLElement | null>;
  readonly page: RefObject<HTMLElement | null>;
  /** Empty surfaces that stand in for those two on the way. */
  readonly boxPlate: RefObject<HTMLElement | null>;
  readonly pagePlate: RefObject<HTMLElement | null>;
  /** What covers the rest of the page behind a large window; else hidden. */
  readonly backdrop: RefObject<HTMLElement | null>;
}

/** Where a picture is: the point of it that it keeps to, and its width. */
interface Picture {
  readonly x: number;
  readonly y: number;
  readonly width: number;
}

/**
 * How far down its box the picture in `canvas` rests, as a part of the room it
 * leaves: at the top 0, in the middle 0.5.
 */
function restOf(canvas: HTMLCanvasElement): number {
  const y = getComputedStyle(canvas).objectPosition;
  const rest = Number.parseFloat(y.split(" ")[1] ?? "") / 100;
  return Number.isFinite(rest) ? rest : 0.5;
}

/** The picture of `canvas` shown whole in `room`. */
function pictureIn(
  { left, top, width, height }: Omit<Surface, "radius">,
  canvas: HTMLCanvasElement,
  rest: number,
): Picture {
  return {
    x: left + width / 2,
    y: top + height * rest,
    width: Math.min(width, (height * canvas.width) / canvas.height),
  };
}

const isShown = (element: HTMLElement) =>
  getComputedStyle(element).display !== "none";

/**
 * Sets the way from `canvas` out to `box` free of what would clip the picture
 * to its new place or cover the plates, and has all that lies beside it come
 * in late. Without a canvas, all that the page shows does.
 */
function clearWay(
  undo: (() => void)[],
  canvas: HTMLCanvasElement | null,
  page: HTMLElement,
  box: HTMLElement,
): void {
  if (canvas === null) {
    for (const element of page.children) {
      comeLate(undo, element);
    }
  }
  let inner: Element = canvas ?? page;
  while (inner !== box) {
    const around = inner.parentElement;
    if (around === null) {
      return;
    }
    for (const element of around.children) {
      if (element !== inner) {
        comeLate(undo, element);
      }
    }
    if (around !== box) {
      setFor(undo, around, {
        overflow: "visible",
        "background-color": "transparent",
      });
    }
    inner = around;
  }
}

/**
 * Zooms the window with the page in it from one layout to the next. The
 * returned function makes the `change` of layout and moves from what showed
 * just before, also in the middle of another zoom or glide. Only a change made
 * through it moves anything, and `onMove` hears of the start and the end.
 *
 * The new layout applies at once and is laid out once; the way there is made
 * of Web Animations that start and end together. The surfaces of the window
 * and of the page are drawn by plates under them meanwhile, without a shadow,
 * and stretched from the old box to the new one. The canvas in the page, if
 * any, is moved and scaled to go on from its exact place in them, as the two
 * boxes may differ in shape. Only the canvas is: noVNC measures the elements
 * around it as they show, so scaling those would leave its picture, and the
 * pointer on it, at the size of that moment. All else in the window has a new
 * place and comes in at the end. The chat beside the window goes along
 * (`moveWindow`). With reduced motion the size just changes.
 */
export function useScreenZoom(
  { box, page, boxPlate, pagePlate, backdrop }: Stage,
  onMove: (moving: boolean) => void,
): (change: () => void) => void {
  /** What ends the zoom on its way; null without one. */
  const motion = useRef<(() => void)[] | null>(null);
  const shadow = useRef<Animation | null>(null);

  useLayoutEffect(
    () => () => {
      if (motion.current !== null) {
        undoAll(motion.current);
        motion.current = null;
      }
    },
    [],
  );

  return (change) => {
    const around = box.current;
    const inside = page.current;
    const under = boxPlate.current;
    const beneath = pagePlate.current;
    const behind = backdrop.current;
    if (
      around === null ||
      inside === null ||
      under === null ||
      beneath === null ||
      behind === null ||
      !moves(around)
    ) {
      change();
      return;
    }
    // Read before React touches the page: the cleanup of a layout effect
    // here would already see the new size.
    const canvas = inside.querySelector("canvas");
    const rest = canvas === null ? 0.5 : restOf(canvas);
    const last = motion.current;
    const fromBox = surfaceOf(last === null ? around : under);
    const fromPage = surfaceOf(last === null ? inside : beneath);
    const fromPicture =
      canvas === null
        ? null
        : pictureIn(
            last === null ? fromPage : canvas.getBoundingClientRect(),
            canvas,
            rest,
          );
    const corners = canvas === null ? 0 : surfaceOf(canvas).radius;
    const covered = isShown(behind) ? getComputedStyle(behind).opacity : "0";

    moveWindow(() => {
      flushSync(change);
    });
    if (last !== null) {
      undoAll(last);
      motion.current = null;
    }
    const toBox = surfaceOf(around);
    const toPage = surfaceOf(inside);
    const covers = isShown(behind);
    // Above an open keyboard the large view may leave the page no height.
    if (
      Math.min(fromBox.width, fromBox.height, toBox.width, toBox.height) <= 0 ||
      Math.min(fromPage.width, fromPage.height) <= 0 ||
      Math.min(toPage.width, toPage.height) <= 0 ||
      samePlace(fromBox, toBox)
    ) {
      if (last !== null) {
        onMove(false);
      }
      return;
    }

    shadow.current?.cancel();
    const undo: (() => void)[] = [];
    const lead = carry(undo, under, fromBox, toBox);
    carry(undo, beneath, fromPage, toPage);
    setFor(undo, around, {
      "background-color": "transparent",
      "box-shadow": "none",
      "outline-color": "transparent",
    });
    clearWay(undo, canvas, inside, around);
    if (canvas !== null && fromPicture !== null) {
      const to = pictureIn(toPage, canvas, rest);
      const origin = `50% ${String(rest * 100)}%`;
      const picture = canvas.animate(
        {
          translate: [
            `${String(fromPicture.x - to.x)}px ${String(fromPicture.y - to.y)}px`,
            "0px 0px",
          ],
          scale: [String(fromPicture.width / to.width), "1"],
          transformOrigin: [origin, origin],
        },
        ZOOM,
      );
      undo.push(() => {
        picture.cancel();
      });
      // The page rounds off what fills it, but only once that is in it.
      const shape = canvas.height / canvas.width;
      if (
        Math.abs(to.width - toPage.width) < 1 &&
        Math.abs(to.width * shape - toPage.height) < 1
      ) {
        const rounded = roundOff(
          canvas,
          {
            ...fromPage,
            width: fromPicture.width,
            height: fromPicture.width * shape,
            radius: corners,
          },
          toPage,
        );
        undo.push(() => {
          rounded.cancel();
        });
      }
    }
    if (covered !== "0" || covers) {
      setFor(undo, behind, { display: "block" });
      const fade = behind.animate(
        { opacity: [covered, covers ? "1" : "0"] },
        ZOOM,
      );
      undo.push(() => {
        fade.cancel();
      });
    }
    motion.current = undo;
    onMove(true);
    lead.onfinish = () => {
      // The finish of a zoom that another one replaced comes too late.
      if (motion.current === undo) {
        undoAll(undo);
        motion.current = null;
        shadow.current = castShadow(around);
        onMove(false);
      }
    };
  };
}
