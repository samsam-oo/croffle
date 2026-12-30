import { useSyncExternalStore } from "react";

/**
 * The column beside the chat that the screen's window lies over while it is
 * docked. The window is no child of the workspace, which lays out the column
 * (PaneColumns), so that it stays one element in every layout; the two agree
 * here, within one frame.
 */
interface Dock {
  /** The width of the column in CSS px; null where there is no room for one. */
  readonly width: number | null;
  /** The ID of the window that lies there; null while the column is closed. */
  readonly window: string | null;
}

let dock: Dock = { width: null, window: null };
const listeners = new Set<() => void>();

function change(next: Partial<Dock>) {
  const { width, window } = { ...dock, ...next };
  if (width !== dock.width || window !== dock.window) {
    dock = { width, window };
    for (const listener of listeners) {
      listener();
    }
  }
}

/** The workspace has a column of `width` CSS px to give, or with null none. */
export function offerDock(width: number | null): void {
  change({ width });
}

/** Opens the column for the window `id`. Returns what closes it again. */
export function takeDock(id: string): () => void {
  change({ window: id });
  return () => {
    if (dock.window === id) {
      change({ window: null });
    }
  };
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useDock(): Dock {
  return useSyncExternalStore(subscribe, () => dock);
}
