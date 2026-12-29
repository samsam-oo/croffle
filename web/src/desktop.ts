/**
 * What the page does only in the macOS and Windows apps, which mark it before
 * any script runs (native/). Everywhere else, browsers and older apps
 * included, nothing here has an effect.
 */

import { useSyncExternalStore } from "react";

/** Whether this page runs in the app for macOS or Windows. */
export function inDesktopApp(): boolean {
  return document.documentElement.dataset["croffleDesktop"] === "true";
}

/** Sent by the desktop app's menu bar or tray entry for this computer. */
const SHOW_NODE = "croffle-show-node";

export function subscribeShowNode(onShow: () => void): () => void {
  window.addEventListener(SHOW_NODE, onShow);
  return () => {
    window.removeEventListener(SHOW_NODE, onShow);
  };
}

function subscribeNodeState(onChange: () => void): () => void {
  window.addEventListener("croffle-node", onChange);
  return () => {
    window.removeEventListener("croffle-node", onChange);
  };
}

function nodeState(): string | undefined {
  return document.documentElement.dataset["croffleNode"];
}

/**
 * The state of the node on this computer, which the app tells the page by
 * itself. Undefined where it does not.
 */
export function useNodeState(): string | undefined {
  return useSyncExternalStore(subscribeNodeState, nodeState);
}

/**
 * Sent by the app about every 15 s while someone uses this computer, in any
 * app and also with the window hidden. It does not tell what they do.
 */
const COMPUTER_INPUT = "croffle-input";

export function subscribeComputerInput(onInput: () => void): () => void {
  window.addEventListener(COMPUTER_INPUT, onInput);
  return () => {
    window.removeEventListener(COMPUTER_INPUT, onInput);
  };
}

/** The app hid its window, which stays in the menu bar or tray. */
let hidden = false;

// From the start of the page, so a view that comes up later knows it too.
window.addEventListener("croffle-hide", () => {
  hidden = true;
});
window.addEventListener("croffle-show", () => {
  hidden = false;
});

/**
 * Whether the app hid its window. The page's own visibility does not tell on
 * every system.
 */
export function isWindowHidden(): boolean {
  return hidden;
}

export function subscribeWindowHidden(onChange: () => void): () => void {
  window.addEventListener("croffle-hide", onChange);
  window.addEventListener("croffle-show", onChange);
  return () => {
    window.removeEventListener("croffle-hide", onChange);
    window.removeEventListener("croffle-show", onChange);
  };
}
