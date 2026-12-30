import { describe, expect, it, vi } from "vitest";

import { captureAnchors, restoreAnchors } from "./anchor";

function log() {
  const scroller = document.createElement("div");
  const list = document.createElement("ol");
  scroller.append(list);
  document.body.append(scroller);
  Object.defineProperty(scroller, "clientHeight", { value: 100 });
  vi.spyOn(scroller, "getBoundingClientRect").mockReturnValue(
    new DOMRect(0, 0, 300, 100),
  );
  const offset = { top: 0 };
  const add = (key: string) => {
    const row = document.createElement("li");
    row.textContent = key;
    vi.spyOn(row, "getBoundingClientRect").mockImplementation(() => {
      const index = Array.prototype.indexOf.call(list.children, row);
      return new DOMRect(
        0,
        offset.top + index * 10 - scroller.scrollTop,
        300,
        10,
      );
    });
    return row;
  };
  const keys = Array.from({ length: 50 }, (_, index) => String(index + 1));
  list.append(...keys.map(add));
  scroller.scrollTop = 200;
  return { scroller, list, keys, add, offset };
}

describe("visible chat anchors", () => {
  it("does not accumulate whole-pixel scroll rounding across consecutive joins", () => {
    const { scroller, list, keys, offset } = log();
    const retained = list.children.item(20);
    if (retained === null) throw new Error("Missing fixture anchor");
    let top = scroller.scrollTop;
    Object.defineProperty(scroller, "scrollTop", {
      get: () => top,
      set: (value: number) => {
        top = Math.round(value);
      },
    });
    const before = retained.getBoundingClientRect().top;
    let anchors = captureAnchors(scroller, list.children, keys);
    let remainder = 0;
    for (let join = 0; join < 20; join += 1) {
      offset.top += 0.3;
      remainder = restoreAnchors(
        scroller,
        list.children,
        keys,
        anchors,
        remainder,
      );
      anchors = captureAnchors(scroller, list.children, keys);
      expect(
        Math.abs(retained.getBoundingClientRect().top - before),
      ).toBeLessThanOrEqual(0.5);
    }
    scroller.remove();
  });
  it("keeps a surviving visible row in place when more than four preceding visible rows disappear", () => {
    const { scroller, list, keys } = log();
    const anchors = captureAnchors(scroller, list.children, keys);
    const retained = list.children.item(26);
    if (retained === null) throw new Error("Missing fixture anchor");
    const before = retained.getBoundingClientRect().top;
    const next = keys.filter((key) => Number(key) < 21 || Number(key) > 26);
    for (const row of Array.from(list.children)) {
      if (!next.includes(row.textContent)) row.remove();
    }
    restoreAnchors(scroller, list.children, next, anchors);
    expect(retained.getBoundingClientRect().top).toBe(before);
    scroller.remove();
  });

  it("preserves physical reader movement before a delayed prepend's next scroll event", () => {
    const { scroller, list, keys, add } = log();
    const anchors = captureAnchors(scroller, list.children, keys);
    const retained = list.children.item(20);
    if (retained === null) throw new Error("Missing fixture anchor");
    scroller.scrollTop -= 7;
    const before = retained.getBoundingClientRect().top;
    const earlier = ["a", "b", "c", "d", "e"];
    list.prepend(...earlier.map(add));
    restoreAnchors(scroller, list.children, [...earlier, ...keys], anchors);
    expect(retained.getBoundingClientRect().top).toBe(before);
    scroller.remove();
  });
});
