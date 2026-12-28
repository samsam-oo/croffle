import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

// jsdom ignores `inert`; browsers give nothing in it the focus.
if (typeof HTMLElement !== "undefined") {
  const { prototype } = HTMLElement;
  const focus = Reflect.get(prototype, "focus");
  prototype.focus = function (...options) {
    if (this.closest("[inert]") === null) focus.apply(this, options);
  };
}

afterEach(() => {
  cleanup();
  // The open page is in the address; the next test starts without one. Tests
  // in the node environment have no address.
  if (typeof window !== "undefined") {
    window.history.replaceState(null, "", "/");
  }
});
