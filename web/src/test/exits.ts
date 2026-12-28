import { onTestFinished, vi } from "vitest";

/**
 * jsdom runs no animations, so a closed dialog is gone at once there. This
 * gives one an exit, which then lasts until an `animationend` named `exit`.
 */
export function stubExits(): void {
  vi.stubGlobal("CSS", { escape: (text: string) => text });
  const style = document.createElement("style");
  style.textContent = `
    [data-slot="dialog-overlay"] { animation-name: enter; }
    [data-slot="dialog-overlay"][data-state="closed"] { animation-name: exit; }
  `;
  document.head.append(style);
  onTestFinished(() => {
    style.remove();
  });
}
