import type { ComponentProps } from "react";

/**
 * Moves the macOS app's window, whose page covers the title bar: Tauri drags
 * the window by this strip along the top edge and zooms it on a double
 * click. Everywhere else it has no height (`--titlebar-height`), so it takes
 * no room and no press. A layer that covers the page brings its own.
 */
export function WindowDragStrip({
  onPointerDown,
}: Pick<ComponentProps<"div">, "onPointerDown">) {
  return (
    <div
      data-tauri-drag-region=""
      aria-hidden="true"
      onPointerDown={onPointerDown}
      className="fixed inset-x-0 top-0 z-modal titlebar-height"
    />
  );
}
