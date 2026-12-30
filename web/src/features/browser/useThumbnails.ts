import { useEffect, useEffectEvent, useRef, useState } from "react";

import { drawPicture } from "./painter";
import type { BrowserTab } from "./session";
import { isBlankTab } from "./tabs";

/** How often it looks whether a tab changed. */
const LOOK_MS = 500;
/** Shortest time between two pictures of a tab, whose title may run on. */
const REFRESH_MS = 3000;
/** Pictures asked for in vain before a tab does without. */
const MAX_TRIES = 3;
/** Most tabs that get a picture. */
const MAX_PICTURES = 50;

/** What was last asked for a tab. */
interface Asked {
  readonly tab: BrowserTab;
  readonly at: number;
  /** Times in a row that it failed. */
  readonly failed: number;
}

/** Whether `tab` is as it was when it was `asked` for. */
function isSame(tab: BrowserTab, asked: Asked): boolean {
  return asked.tab.title === tab.title && asked.tab.url === tab.url;
}

function isDue(tab: BrowserTab, asked: Asked | undefined): boolean {
  return (
    asked === undefined ||
    ((!isSame(tab, asked) || (asked.failed > 0 && asked.failed < MAX_TRIES)) &&
      performance.now() - asked.at >= REFRESH_MS)
  );
}

/**
 * Keeps a picture of each of `tabs` for as long as it is mounted, asking
 * `load` for one after the other, and again once the title or address of a
 * tab changed. `attach` gives a tab the canvas it is drawn on, and `drawn` has
 * the tabs that have one.
 */
export function useThumbnails(
  tabs: readonly BrowserTab[],
  load: (tab: string) => Promise<Blob>,
) {
  const canvases = useRef(new Map<string, HTMLCanvasElement>());
  const asked = useRef(new Map<string, Asked>());
  const [drawn, setDrawn] = useState<ReadonlySet<string>>(new Set());

  /** The next tab in need of a picture, noted as asked for. */
  const take = useEffectEvent((): string | null => {
    const due = tabs
      .slice(0, MAX_PICTURES)
      .find(
        (tab) =>
          tab.id !== null &&
          !isBlankTab(tab) &&
          isDue(tab, asked.current.get(tab.id)),
      );
    if (due === undefined || due.id === null) {
      return null;
    }
    const before = asked.current.get(due.id);
    asked.current.set(due.id, {
      tab: due,
      at: performance.now(),
      // Until it is there.
      failed:
        before !== undefined && isSame(due, before) ? before.failed + 1 : 1,
    });
    return due.id;
  });
  const fetch = useEffectEvent(load);

  useEffect(() => {
    let ended = false;
    let timer: number | undefined;
    const draw = async (id: string) => {
      const picture = await fetch(id);
      await drawPicture(canvases.current.get(id), picture);
      const done = asked.current.get(id);
      if (!ended && done !== undefined) {
        asked.current.set(id, { ...done, failed: 0 });
        setDrawn((before) =>
          before.has(id) ? before : new Set(before).add(id),
        );
      }
    };
    const turn = () => {
      if (ended) {
        return;
      }
      const id = take();
      if (id === null) {
        timer = window.setTimeout(turn, LOOK_MS);
      } else {
        // A tab without a picture shows its icon.
        draw(id).then(turn, turn);
      }
    };
    turn();
    const notes = asked.current;
    return () => {
      ended = true;
      window.clearTimeout(timer);
      notes.clear();
    };
  }, []);

  return {
    drawn,
    attach: (id: string, canvas: HTMLCanvasElement) => {
      canvases.current.set(id, canvas);
      return () => {
        canvases.current.delete(id);
      };
    },
  };
}
