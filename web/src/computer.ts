import { inAndroidApp } from "./android";
import { inDesktopApp } from "./desktop";
import { inIosApp } from "./ios";

const APPLE = /Macintosh|iPhone|iPad|iPod/u;

/**
 * Whether this is an iPhone or iPad, in the app or in any browser. An iPad may
 * also call itself a Macintosh, but has a touch screen.
 */
export function onAppleTouch(): boolean {
  const { userAgent, maxTouchPoints } = navigator;
  return (
    APPLE.test(userAgent) &&
    (maxTouchPoints > 1 || !userAgent.includes("Macintosh"))
  );
}

/** Whether this is a Mac, in the app or in any browser. */
export function onMac(): boolean {
  return APPLE.test(navigator.userAgent) && !onAppleTouch();
}

/** Whether this device is a computer; a browser tells by its main pointer. */
export function onComputer(): boolean {
  if (inIosApp() || inAndroidApp()) return false;
  return (
    inDesktopApp() ||
    !("matchMedia" in window) ||
    window.matchMedia("(hover: hover) and (pointer: fine)").matches
  );
}
