import { afterEach, describe, expect, it, vi } from "vitest";

import {
  loadRosterWidth,
  loadScreenWidth,
  rosterBox,
  saveRosterWidth,
  saveScreenWidth,
  screenBox,
} from "./paneWidths";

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

describe("screen width storage", () => {
  const SCREEN = "croffle.screen-width";

  it("keeps a chosen width apart from the bot list's, and drops it on reset", () => {
    saveRosterWidth(320);
    saveScreenWidth(800);
    expect(loadScreenWidth()).toBe(800);
    expect(localStorage.getItem(ENTRY)).toBe('{"roster":320}');
    saveScreenWidth(undefined);
    expect(localStorage.getItem(SCREEN)).toBeNull();
  });

  it("starts on the default for anything but a positive whole number", () => {
    for (const saved of ["", "0", "-4", "8.5", "wide", "1e300", "{}"]) {
      localStorage.setItem(SCREEN, saved);
      expect(loadScreenWidth()).toBeUndefined();
    }
  });

  it("does without storage", () => {
    deny("getItem", "setItem", "removeItem");
    saveScreenWidth(800);
    saveScreenWidth(undefined);
    expect(loadScreenWidth()).toBeUndefined();
  });
});

describe("screenBox", () => {
  const box = (
    width: number,
    { screen, roster }: { screen?: number; roster?: number } = {},
    inbox = false,
  ) => screenBox(screen, roster, width, REM, inbox);

  it("starts at 55% of the workspace, and leaves the chat 24.5rem", () => {
    expect(box(2400)?.width).toBe(1320);
    expect(box(1490)?.width).toBe(1490 - 280 - 392);
  });

  it("keeps the width chosen between its least and the chat's 23rem", () => {
    expect(box(1490, { screen: 600 })).toEqual({
      width: 600,
      min: 456,
      max: 842,
    });
    expect(box(1490, { screen: 100 })?.width).toBe(456);
    expect(box(1490, { screen: 2000 })?.width).toBe(842);
  });

  it("has no room where the bot list and the chat need it", () => {
    expect(box(1103)).toBeNull();
    expect(box(1104)?.width).toBe(456);
    // Opening the Inbox, which needs more, takes no place away.
    expect(box(1103, {}, true)).toBeNull();
    expect(box(1104, {}, true)?.width).toBe(384);
  });

  it("has a widened bot list give way, but not one narrower than usual", () => {
    expect(box(1200, { roster: 500 })?.width).toBe(456);
    expect(rosterBox(500, 1200, REM, false, true).width).toBe(376);
    expect(box(1050, { roster: 224 })?.width).toBe(456);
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
