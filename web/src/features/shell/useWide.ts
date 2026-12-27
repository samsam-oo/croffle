import { useSyncExternalStore } from "react";

/** The side-by-side layout starts at the `lg` breakpoint in tokens.css. */
const WIDE = "(min-width: 64rem)";

function subscribeWide(onChange: () => void): () => void {
  if (!("matchMedia" in window)) {
    return () => undefined;
  }
  const list = window.matchMedia(WIDE);
  list.addEventListener("change", onChange);
  return () => {
    list.removeEventListener("change", onChange);
  };
}

/** Whether the panes show side by side; without matchMedia, assume a desktop. */
export function useWide(): boolean {
  return useSyncExternalStore(
    subscribeWide,
    () => ("matchMedia" in window ? window.matchMedia(WIDE).matches : true),
    () => true,
  );
}
