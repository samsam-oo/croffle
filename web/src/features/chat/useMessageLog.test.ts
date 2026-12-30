import { describe, expect, it, vi } from "vitest";

import { nearStart } from "./useMessageLog";

describe("older-history lookahead", () => {
  it("is bounded on a tall view and only looks ahead after upward reader motion", () => {
    const scroller = document.createElement("div");
    const runway = document.createElement("div");
    Object.defineProperty(scroller, "clientHeight", { value: 4000 });
    vi.spyOn(runway, "getBoundingClientRect").mockReturnValue(
      new DOMRect(0, 0, 300, 3000),
    );
    // A large monitor must not pull pages several thousand pixels before
    // their messages can be reached, or start doing so just by opening.
    scroller.scrollTop = 6000;
    expect(nearStart(scroller, runway, true)).toBe(false);
    scroller.scrollTop = 3500;
    expect(nearStart(scroller, runway, true)).toBe(true);
    expect(nearStart(scroller, runway)).toBe(false);
  });
});
