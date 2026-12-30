import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, expect, vi } from "vitest";

const transport = vi.hoisted(() => ({ fetch: globalThis.fetch }));

// UI/service suites may retain request-shaped fixture records. Only their
// explicitly replaced fetch function is called; missing fixtures fail closed.
// Actual RPC/auth and codec suites remain unmocked.
vi.mock(import("../features/connection/domainRpc"), async (importOriginal) => {
  const actual = await importOriginal();
  // Defer fixture dependencies until test mocks have registered: a static
  // import here would cache rpc.ts before suites can mock its transport.
  const { invokeFixture, unavailableFixture } =
    await import("./domainFixtures");
  return {
    ...actual,
    invoke: vi.fn((...args: Parameters<typeof actual.invoke>) => {
      const test = expect.getState().testPath ?? "";
      if (/\/(?:rpc|domainRpc|httpRpc)\.test\.ts$/.test(test)) {
        return actual.invoke(...args);
      }
      return invokeFixture(
        globalThis.fetch === transport.fetch
          ? unavailableFixture
          : globalThis.fetch,
        ...args,
      );
    }),
  };
});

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
