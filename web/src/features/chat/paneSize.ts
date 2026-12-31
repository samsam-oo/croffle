/**
 * What tokens.css lays out differently in a chat pane of little room, such as
 * over a keyboard that covers the page: `data-pane-room` on it names each of
 * these that holds. A size container would tell the same, but WebKit styles
 * everything in one again whenever its size changes, so a whole chat as the
 * keyboard opens and closes. The attribute only changes at these limits.
 */

/** Limits in rem: at least `width` or under `narrower`, and under `shorter`. */
const ROOMS = [
  { name: "flat", width: 40, narrower: Infinity, shorter: 16 },
  { name: "row", width: 30, narrower: Infinity, shorter: 20 },
  { name: "short", width: 0, narrower: Infinity, shorter: 26 },
  { name: "cramped", width: 0, narrower: Infinity, shorter: 21 },
  { name: "shallow", width: 0, narrower: Infinity, shorter: 17 },
  { name: "tight", width: 0, narrower: 19, shorter: Infinity },
] as const;

/**
 * A ref for the pane: measures it before it first shows, and in the frame of
 * each later change. Without a ResizeObserver there is room for everything.
 */
export function trackPaneSize(pane: HTMLElement): (() => void) | undefined {
  if (typeof ResizeObserver === "undefined") return undefined;
  const measure = () => {
    const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
    const width = pane.clientWidth / rem;
    const height = pane.clientHeight / rem;
    // Not laid out, as while it is hidden: the last answer stays.
    if (!(width > 0 && height > 0)) return;
    const room = ROOMS.filter(
      (limit) =>
        width >= limit.width &&
        width < limit.narrower &&
        height < limit.shorter,
    )
      .map(({ name }) => name)
      .join(" ");
    if (pane.dataset["paneRoom"] !== room) pane.dataset["paneRoom"] = room;
  };
  measure();
  const observer = new ResizeObserver(measure);
  observer.observe(pane);
  return () => {
    observer.disconnect();
  };
}
