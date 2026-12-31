import { type RefObject, useLayoutEffect } from "react";

import { followWindow } from "./dock";
import {
  carry,
  moves,
  setFor,
  type Surface,
  surfaceOf,
  undoAll,
  ZOOM,
} from "./motion";

/** One part of the pane, and by which of its edges it keeps its place. */
interface Part {
  readonly element: HTMLElement;
  readonly keeps: "left" | "middle" | "right";
}

/**
 * What the pane is made of: a header with something at either end and the rest
 * in the middle, and what is under it, all of that in the middle too. Of what
 * is at an end each part goes by itself, as some of it is placed by the header.
 */
function partsOf(header: HTMLElement): readonly Part[] {
  const parts: Part[] = [];
  const add = (element: Element | null, keeps: Part["keeps"]) => {
    if (element instanceof HTMLElement) {
      parts.push({ element, keeps });
    }
  };
  for (const element of header.children) {
    if (element === header.firstElementChild) {
      add(element, "left");
    } else if (element === header.lastElementChild) {
      for (const part of element.children) {
        add(part, "right");
      }
    } else {
      add(element, "middle");
    }
  }
  for (const element of header.parentElement?.children ?? []) {
    if (element !== header) {
      add(element, "middle");
    }
  }
  return parts;
}

/** Where `part` keeps its place, in px from the left of the viewport. */
function placeOf({ element, keeps }: Part): number {
  const { left, right } = element.getBoundingClientRect();
  return keeps === "left"
    ? left
    : keeps === "right"
      ? right
      : (left + right) / 2;
}

/** The page in `pane` with the surface of its own, around `header`. */
function frameOf(pane: HTMLElement, header: HTMLElement): HTMLElement | null {
  let frame: HTMLElement | null = header;
  while (frame !== null && frame.parentElement !== pane) {
    frame = frame.parentElement;
  }
  return frame;
}

/**
 * While the window beside the chat in `pane` comes or goes with a zoom, takes
 * the chat along to its new width. It is laid out once, at that width; then its
 * parts only move from where they showed, and `plate`, a hidden surface like
 * the chat's own behind it, narrows along with them.
 */
export function usePaneGlide(
  pane: RefObject<HTMLElement | null> | undefined,
  plate: RefObject<HTMLElement | null>,
): void {
  useLayoutEffect(() => {
    let running: (() => void)[] | null = null;
    const end = () => {
      if (running !== null) {
        undoAll(running);
        running = null;
      }
    };
    const stop = followWindow(() => {
      const around = pane?.current ?? null;
      const header = around?.querySelector("header") ?? null;
      const frame =
        around === null || header === null ? null : frameOf(around, header);
      const under = plate.current;
      if (
        header === null ||
        frame === null ||
        under === null ||
        !moves(frame)
      ) {
        return end;
      }
      const parts = partsOf(header).map((part) => ({
        part,
        from: placeOf(part),
      }));
      const shown = surfaceOf(frame);
      const stretched = running === null ? shown : surfaceOf(under);
      const from: Surface = stretched.width > shown.width ? stretched : shown;
      return () => {
        end();
        const to = surfaceOf(frame);
        if (to.width <= 0) {
          return;
        }
        const undo: (() => void)[] = [];
        let lead: Animation | null = null;
        for (const { part, from } of parts) {
          const by = from - placeOf(part);
          if (Math.abs(by) >= 1) {
            const motion = part.element.animate(
              { transform: [`translateX(${String(by)}px)`, "translateX(0px)"] },
              ZOOM,
            );
            undo.push(() => {
              motion.cancel();
            });
            lead = motion;
          }
        }
        if (from.width - to.width >= 1) {
          // What leaves to the left shows beyond its new edge until it is in.
          setFor(undo, frame, { overflow: "visible" });
          lead = carry(undo, under, from, to);
        }
        if (lead === null) {
          return;
        }
        running = undo;
        lead.onfinish = () => {
          if (running === undo) {
            end();
          }
        };
      };
    });
    return () => {
      stop();
      end();
    };
  }, [pane, plate]);
}
