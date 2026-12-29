import { afterEach, describe, expect, it, vi } from "vitest";

import { loadRosterWidth, rosterBox, saveRosterWidth } from "./paneWidths";

const ENTRY = "croffle.pane-widths";
const REM = 16;

/** The storage calls named fail, as when the browser denies access. */
function deny(...methods: ("getItem" | "setItem" | "removeItem")[]) {
  for (const method of methods) {
    vi.spyOn(Storage.prototype, method).mockImplementation(() => {
      throw new DOMException("denied", "SecurityError");
    });
  }
}

afterEach(() => {
  localStorage.clear();
});

describe("bot list width storage", () => {
  it("saves a chosen width and removes the entry without one", () => {
    saveRosterWidth(320);
    expect(loadRosterWidth()).toBe(320);

    saveRosterWidth(undefined);
    expect(localStorage.getItem(ENTRY)).toBeNull();
  });

  it("ignores the width once saved for the former screen panel", () => {
    localStorage.setItem(ENTRY, '{"screen":400}');
    expect(loadRosterWidth()).toBeUndefined();

    localStorage.setItem(ENTRY, '{"roster":320,"screen":400}');
    expect(loadRosterWidth()).toBe(320);

    saveRosterWidth(336);
    expect(localStorage.getItem(ENTRY)).toBe('{"roster":336}');
  });

  it("loads only a positive whole number", () => {
    for (const saved of [
      '{"roster":0}',
      '{"roster":-4}',
      '{"roster":320.5}',
      '{"roster":"320"}',
      '{"roster":1e300}',
      "{",
      "null",
      "320",
      "[320]",
    ]) {
      localStorage.setItem(ENTRY, saved);
      expect(loadRosterWidth()).toBeUndefined();
    }
  });

  it("starts on the default when reading storage is denied", () => {
    deny("getItem");
    expect(loadRosterWidth()).toBeUndefined();
  });

  it("keeps the saved width when a write is denied", () => {
    localStorage.setItem(ENTRY, '{"roster":320}');
    deny("setItem", "removeItem");
    saveRosterWidth(400);
    saveRosterWidth(undefined);
    vi.restoreAllMocks();

    expect(loadRosterWidth()).toBe(320);
  });
});

describe("rosterBox", () => {
  it("starts at 17.5rem in any window", () => {
    expect(rosterBox(undefined, 1440, REM)).toEqual({
      width: 280,
      min: 224,
      max: 1072,
    });
    expect(rosterBox(undefined, 1024, REM).width).toBe(280);
  });

  it("scales the default and the minimums with the root font size", () => {
    expect(rosterBox(undefined, 1440, 20)).toEqual({
      width: 350,
      min: 280,
      max: 980,
    });
  });

  it("keeps a chosen width between its minimum and the conversation's", () => {
    expect(rosterBox(450, 1100, REM).width).toBe(450);
    expect(rosterBox(100, 1100, REM).width).toBe(224);
    // 1100px leaves 732px beside the 23rem conversation, and 1920px room
    // for the chosen width again.
    expect(rosterBox(900, 1100, REM).width).toBe(732);
    expect(rosterBox(900, 1920, REM).width).toBe(900);
  });

  it("gives the Inbox at least 22rem, and more where the user chose more", () => {
    expect(rosterBox(undefined, 1024, REM, true)).toEqual({
      width: 352,
      min: 352,
      max: 656,
    });
    expect(rosterBox(450, 1100, REM, true).width).toBe(450);
  });
});
