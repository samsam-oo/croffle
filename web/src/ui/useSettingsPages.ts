import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { OpenPage, SettingsPages } from "./settings-pages";

/** Where a page of Settings was scrolled, and which one it is. */
export interface ScrollPlace {
  readonly page: string;
  readonly top: number;
}

/** The pages that are open over a page of Settings, for its shell. */
export function useSettingsPages({
  wide,
  from,
  beneath,
  onKey,
  scrolled,
  onUncovered,
}: {
  readonly wide: boolean;
  readonly from: string;
  /** The panes that may lie under them, the lowest first. */
  readonly beneath: () => readonly HTMLElement[];
  readonly onKey: SettingsPages["onKey"];
  /** Where the page under them is, or null while it is hidden. */
  readonly scrolled: () => ScrollPlace | null;
  /** Once none is left: returns the page to where it was. */
  readonly onUncovered: (place: ScrollPlace) => void;
}) {
  const [host, setHost] = useState<HTMLElement | null>(null);
  const [pages, setPages] = useState<readonly OpenPage[]>([]);
  const place = useRef<ScrollPlace | null>(null);
  const pending = useRef<
    readonly { readonly page: OpenPage; readonly after: () => void }[]
  >([]);
  const ended = useRef(Number.NEGATIVE_INFINITY);
  const latest = useRef({ beneath, onKey, scrolled, onUncovered });
  useLayoutEffect(() => {
    latest.current = { beneath, onKey, scrolled, onUncovered };
  });
  const open = useCallback<SettingsPages["open"]>((page) => {
    place.current = latest.current.scrolled() ?? place.current;
    setPages((current) => [...current, page]);
    return (after) => {
      pending.current = [...pending.current, { page, after }];
      setPages((current) => current.filter((entry) => entry !== page));
    };
  }, []);
  useLayoutEffect(() => {
    if (pages.length === 0 && place.current !== null) {
      latest.current.onUncovered(place.current);
      place.current = null;
    }
    // One may have closed since these were rendered.
    const closed = pending.current.filter(({ page }) => !pages.includes(page));
    if (closed.length === 0) return;
    pending.current = pending.current.filter(({ page }) =>
      pages.includes(page),
    );
    ended.current = performance.now();
    for (const { after } of closed) after();
  }, [pages]);
  const context = useMemo<SettingsPages>(
    () => ({
      host,
      wide,
      from,
      pages,
      beneath: () => latest.current.beneath(),
      open,
      // What another one leaves to do waits until this render has committed.
      replaces: () => pending.current.length > 0,
      onKey: (event) => latest.current.onKey(event),
    }),
    [host, wide, from, pages, open],
  );
  return {
    setHost,
    pages,
    context,
    /** Whether one has closed since `time`, and has returned the focus. */
    endedSince: (time: number) => ended.current >= time,
    /** Ends those that the address does not name and so would not end. */
    end: () => {
      for (const page of pages) page.end?.();
    },
  };
}
