import { useEffectEvent, useLayoutEffect } from "react";

import { browserMoved } from "./paneSlide";

/**
 * Something open that going elsewhere would take with it: a detail page of
 * Settings or a drawer over a chat. It stands between the user and the next
 * page while something in it is not saved, and a drawer that fills a phone
 * also takes Back for itself.
 */
export interface Stay {
  /** Whether going elsewhere now would lose something. */
  readonly unsaved: () => boolean;
  /** Leaves and then runs `go`, asking first if something would be lost. */
  readonly leave: (go: () => void) => void;
  /** Nothing in it is to be kept any more, such as once it is saved. */
  readonly release: () => void;
  /** Whether Back closes this alone. */
  readonly covers: () => boolean;
}

/** From the lowest to the one on top. */
const stays: Stay[] = [];
/** A step within what is open, which loses nothing, is being taken. */
let within = false;
/** The browser has just moved the pages itself; see `browserMoved`. */
let moved = false;

/** Closing the tab or loading another page asks too, in the browser's words. */
function holdPage(event: BeforeUnloadEvent): void {
  if (wouldLose()) event.preventDefault();
}

/** Lets `stay` have its say while `open`. */
export function useStay(stay: Stay, open: boolean): void {
  const unsaved = useEffectEvent(() => stay.unsaved());
  const leave = useEffectEvent((go: () => void) => {
    stay.leave(go);
  });
  const release = useEffectEvent(() => {
    stay.release();
  });
  const covers = useEffectEvent(() => stay.covers());
  useLayoutEffect(() => {
    if (!open) return;
    const entry: Stay = {
      unsaved: () => unsaved(),
      leave: (go) => {
        leave(go);
      },
      release: () => {
        release();
      },
      covers: () => covers(),
    };
    stays.push(entry);
    window.addEventListener("beforeunload", holdPage);
    return () => {
      stays.splice(stays.indexOf(entry), 1);
      if (stays.length === 0) {
        window.removeEventListener("beforeunload", holdPage);
      }
    };
  }, [open]);
}

function unsavedStay(): Stay | undefined {
  return within ? undefined : stays.findLast((stay) => stay.unsaved());
}

/** Whether going elsewhere now would lose something. */
export function wouldLose(): boolean {
  return unsavedStay() !== undefined;
}

/** Runs `go`, once the user has agreed to lose what is not saved. */
export function leaveThen(go: () => void): void {
  const stay = unsavedStay();
  if (stay === undefined) go();
  else stay.leave(go);
}

/** Runs `step`, which stays within what is open, without asking. */
export function stepWithin(step: () => void): void {
  const before = within;
  within = true;
  try {
    step();
  } finally {
    within = before;
  }
}

/** What is open closes now and has nothing left to keep. */
export function releaseStays(): void {
  for (const stay of stays) stay.release();
}

/** Whether what closes now has already been moved off by the browser. */
export function movedOff(): boolean {
  return moved;
}

/**
 * What to do in place of the step back that the browser has just taken with
 * `event`: close what covers the screen, or ask about what is not saved. It
 * gets what takes the step after all. Null when nothing is in the way.
 */
export function insteadOfBack(
  event: PopStateEvent,
): ((back: () => void) => void) | null {
  moved = browserMoved(event);
  window.setTimeout(() => {
    moved = false;
  });
  const top = stays.at(-1);
  if (top === undefined) return null;
  if (top.covers()) {
    return () => {
      top.leave(() => undefined);
    };
  }
  return wouldLose() ? leaveThen : null;
}
