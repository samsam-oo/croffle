import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

afterEach(() => {
  cleanup();
  // The open page is in the address; the next test starts without one. Tests
  // in the node environment have no address.
  if (typeof window !== "undefined") {
    window.history.replaceState(null, "", "/");
  }
});
