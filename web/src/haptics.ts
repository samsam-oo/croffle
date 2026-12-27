import { haptic, inIosApp } from "./ios";

/** Request one light pulse from a user action, never from a state change. */
export function selectionFeedback(): void {
  if (inIosApp()) {
    haptic("selection");
    return;
  }

  if (navigator.maxTouchPoints === 0) return;
  try {
    if (typeof navigator.vibrate === "function") navigator.vibrate(10);
  } catch (error) {
    // A browser policy can block vibration instead of returning false.
    if (
      !(error instanceof DOMException) ||
      (error.name !== "SecurityError" && error.name !== "NotAllowedError")
    ) {
      throw error;
    }
  }
}
