import { inAndroidApp } from "./android";
import { inDesktopApp } from "./desktop";
import { inIosApp } from "./ios";

/** Whether this device is a computer; a browser tells by its main pointer. */
export function onComputer(): boolean {
  if (inIosApp() || inAndroidApp()) return false;
  return (
    inDesktopApp() ||
    !("matchMedia" in window) ||
    window.matchMedia("(hover: hover) and (pointer: fine)").matches
  );
}
