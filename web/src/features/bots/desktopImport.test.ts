import { invoke, isTauri } from "@tauri-apps/api/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { t } from "../../i18n";
import {
  desktopImportProblem,
  discoverDesktopBots,
  hasDesktopImport,
  loadDesktopBot,
} from "./desktopImport";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: vi.fn(() => false),
}));

const bot = { id: "hermes", label: "Hermes Agent" };
const maus = { id: ".openmausbot/fake-bot_1", label: "OpenMausBot · Pip" };
const encoder = new TextEncoder();

/** What `desktopImportProblem` has the page say. */
function problemText(...args: Parameters<typeof desktopImportProblem>) {
  const key = desktopImportProblem(...args);
  return key && t(key);
}

function record(path: string, bytes = new Uint8Array(), size = bytes.length) {
  const name = encoder.encode(path);
  const frame = new Uint8Array(8 + name.length + bytes.length);
  const header = new DataView(frame.buffer);
  header.setUint32(0, name.length, true);
  header.setUint32(4, size, true);
  frame.set(name, 8);
  frame.set(bytes, 8 + name.length);
  return frame;
}

function bundle(...frames: Uint8Array[]) {
  const bytes = new Uint8Array(
    frames.reduce((n, frame) => n + frame.length, 0),
  );
  let offset = 0;
  for (const frame of frames) {
    bytes.set(frame, offset);
    offset += frame.length;
  }
  return bytes.buffer;
}

beforeEach(() => {
  document.documentElement.dataset["croffleBotImport"] = "true";
  // As in a desktop app from before OpenMausBot imports.
  vi.mocked(invoke).mockRejectedValue(new Error("command missing"));
});

afterEach(() => {
  const markers = document.documentElement.dataset;
  delete markers["croffleBotImport"];
  delete markers["croffleDesktop"];
  delete markers["croffleAndroid"];
  delete markers["croffleIos"];
  vi.mocked(invoke).mockReset();
  vi.mocked(isTauri).mockReset();
  vi.unstubAllGlobals();
});

describe("desktop bot discovery", () => {
  it("never invokes a desktop command in a browser", async () => {
    delete document.documentElement.dataset["croffleBotImport"];
    expect(hasDesktopImport()).toBe(false);
    await expect(discoverDesktopBots()).rejects.toThrow();
    await expect(loadDesktopBot(bot, false)).rejects.toThrow();
    expect(invoke).not.toHaveBeenCalled();
  });

  it.each(["croffleAndroid", "croffleIos"])(
    "does not search a mobile shell marked %s",
    async (marker) => {
      delete document.documentElement.dataset["croffleBotImport"];
      document.documentElement.dataset[marker] = "true";
      vi.mocked(isTauri).mockReturnValue(true);
      await expect(discoverDesktopBots()).rejects.toThrow("unavailable");
      expect(invoke).not.toHaveBeenCalled();
    },
  );

  it.each([
    ["Linux; Android 15", 5],
    ["iPhone", 5],
    ["Macintosh; Intel Mac OS X", 5],
  ] as const)("does not probe unmarked mobile Tauri (%s)", (ua, touch) => {
    delete document.documentElement.dataset["croffleBotImport"];
    vi.mocked(isTauri).mockReturnValue(true);
    vi.stubGlobal("navigator", { userAgent: ua, maxTouchPoints: touch });
    expect(hasDesktopImport()).toBe(false);
  });

  it("discovers without the import marker and only loads on request", async () => {
    delete document.documentElement.dataset["croffleBotImport"];
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(invoke).mockResolvedValueOnce(["hermes"]);
    await expect(discoverDesktopBots()).resolves.toEqual([bot]);
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["discover_local_bots"],
      ["discover_local_openmausbots"],
    ]);

    vi.mocked(invoke).mockResolvedValueOnce(bundle(record("SOUL.md")));
    await expect(loadDesktopBot(bot, false)).resolves.toMatchObject([
      { name: "SOUL.md" },
    ]);
  });

  it("distinguishes unavailable discovery from finding no matches", async () => {
    delete document.documentElement.dataset["croffleBotImport"];
    document.documentElement.dataset["croffleDesktop"] = "true";
    vi.mocked(invoke).mockRejectedValueOnce(new Error("command missing"));
    const problem = await discoverDesktopBots().catch((reason: unknown) =>
      problemText(reason, "discovery"),
    );
    expect(problem).toMatch(/could not search this computer/iu);
    expect(problem).not.toMatch(/command missing/u);
    vi.mocked(invoke).mockResolvedValueOnce([]);
    await expect(discoverDesktopBots()).resolves.toEqual([]);
  });

  it("distinguishes both OpenManus installs without loading either", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(["openmanus-hidden", "openmanus"]);
    const found = await discoverDesktopBots();
    expect(found.map((entry) => entry.id)).toEqual([
      "openmanus-hidden",
      "openmanus",
    ]);
    expect(found[0]?.label).not.toEqual(found[1]?.label);
    expect(invoke).not.toHaveBeenCalledWith(
      "load_local_bot",
      expect.anything(),
    );
  });

  it("adds OpenMausBot bots by name and tells equal names apart", async () => {
    const other = ".openmausbot-server/fake-bot_2";
    vi.mocked(invoke)
      .mockResolvedValueOnce(["hermes"])
      .mockResolvedValueOnce([
        { id: maus.id, name: "Pip" },
        { id: other, name: "Pip" },
      ]);
    await expect(discoverDesktopBots()).resolves.toEqual([
      bot,
      { id: maus.id, label: "OpenMausBot · Pip (1)" },
      { id: other, label: "OpenMausBot · Pip (2)" },
    ]);
  });

  it("rejects invalid OpenMausBot discovery replies", async () => {
    const entry = { id: maus.id, name: "Pip" };
    for (const reply of [
      null,
      [maus.id],
      [entry, entry],
      [{ id: maus.id }],
      [{ ...entry, path: "/private" }],
      [{ ...entry, id: ".openmausbot" }],
      [{ ...entry, id: "hermes" }],
      [{ ...entry, name: "" }],
      [{ ...entry, name: "Pip\u0000" }],
      [{ ...entry, name: "é".repeat(101) }],
      Array.from({ length: 129 }, (_, i) => ({
        id: `.openmausbot/${String(i)}`,
        name: "Pip",
      })),
    ]) {
      vi.mocked(invoke)
        .mockResolvedValueOnce(["hermes"])
        .mockResolvedValueOnce(reply);
      await expect(discoverDesktopBots()).rejects.toThrow("invalid");
    }
  });

  it("rejects duplicate, unknown and path-bearing IDs before loading", async () => {
    for (const reply of [
      ["hermes", "hermes"],
      ["openclaw", "other"],
      [{ id: "hermes", path: "/private" }],
      "openclaw",
    ]) {
      vi.mocked(invoke).mockResolvedValueOnce(reply);
      await expect(discoverDesktopBots()).rejects.toThrow();
    }
    vi.mocked(invoke).mockClear();
    await expect(
      loadDesktopBot({ ...bot, id: "../home" }, false),
    ).rejects.toThrow();
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("desktop bot preview", () => {
  it("returns no files for a history-only installation before opt-in", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(new ArrayBuffer(0));
    await expect(loadDesktopBot(bot, false)).resolves.toEqual([]);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("load_local_bot", {
      bot: "hermes",
      history: false,
    });
  });

  it("reads topic and daily notes only from an OpenMausBot bot", async () => {
    const paths = ["memory/travel.md", "memory/log/2026-12-01.md"];
    const reply = bundle(...paths.map((path) => record(path)));
    vi.mocked(invoke).mockResolvedValueOnce(reply);
    const files = await loadDesktopBot(maus, false);
    expect(files.map((file) => file.webkitRelativePath)).toEqual(
      paths.map((path) => `openmausbot/${path}`),
    );
    expect(invoke).toHaveBeenCalledExactlyOnceWith("load_local_bot", {
      bot: maus.id,
      history: false,
    });
    for (const path of paths) {
      vi.mocked(invoke).mockResolvedValueOnce(record(path).buffer);
      await expect(loadDesktopBot(bot, false)).rejects.toThrow("invalid");
    }
    for (const path of ["bots.json", "memory/threads/a.md", "state.db"]) {
      vi.mocked(invoke).mockResolvedValueOnce(record(path).buffer);
      await expect(loadDesktopBot(maus, true)).rejects.toThrow("invalid");
    }
  });

  it("keeps UTF-8 names, empty files and opaque database bytes separate", async () => {
    const raw = new Uint8Array([255, 0, 1, 2]);
    vi.mocked(invoke).mockResolvedValueOnce(
      bundle(record("skills/書/SKILL.md"), record("state.db", raw)),
    );
    const files = await loadDesktopBot(bot, true);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("load_local_bot", {
      bot: "hermes",
      history: true,
    });
    expect(files).toMatchObject([
      {
        name: "SKILL.md",
        webkitRelativePath: "local/skills/書/SKILL.md",
        size: 0,
      },
      { name: "state.db", webkitRelativePath: "local/state.db", size: 4 },
    ]);
    expect(await files[1]?.arrayBuffer()).toEqual(raw.buffer);
  });

  it.each([
    "skills/../SKILL.md",
    "skills/COM1/SKILL.md",
    "skills/config/SKILL.md",
    "skills/.private/SKILL.md",
    "skills/a\\b/SKILL.md",
    "skills/scripts/SKILL.md",
    "config.json",
    "state.db-wal",
    "state.db-journal",
    "\uFEFFMEMORY.md",
  ])("rejects the whole reply for %s even with history", async (path) => {
    vi.mocked(invoke).mockResolvedValueOnce(
      bundle(record("SOUL.md"), record(path)),
    );
    await expect(loadDesktopBot(bot, true)).rejects.toThrow();
  });

  it.each(["state.db", "history.json", "agents/main/sessions/a.jsonl"])(
    "refuses %s without history consent",
    async (path) => {
      vi.mocked(invoke).mockResolvedValueOnce(record(path).buffer);
      await expect(loadDesktopBot(bot, false)).rejects.toThrow();
    },
  );

  it("rejects malformed UTF-8, duplicate paths, truncation and JSON fallback", async () => {
    const invalidName = record("skills/x/SKILL.md");
    invalidName[8 + "skills/".length] = 0xff;
    const valid = record("SOUL.md");
    for (const reply of [
      Array.from(valid),
      new ArrayBuffer(1),
      [],
      invalidName.buffer,
      bundle(valid, valid),
      bundle(valid, valid.subarray(0, 7)),
      valid.buffer.slice(0, -1),
      record("SOUL.md", new Uint8Array([1]), 2).buffer,
      record("").buffer,
    ]) {
      vi.mocked(invoke).mockResolvedValueOnce(reply);
      await expect(loadDesktopBot(bot, false)).rejects.toThrow();
    }
  });

  it("bounds declared sizes before reading missing bodies", async () => {
    for (const [name, mib] of [
      ["SOUL.md", 10],
      ["state.db", 64],
    ] as const) {
      vi.mocked(invoke).mockResolvedValueOnce(
        record(name, undefined, mib * 1024 * 1024 + 1).buffer,
      );
      await expect(loadDesktopBot(bot, true)).rejects.toThrow("large");
    }
  });

  it("limits file count and aggregate UTF-8 path bytes independently", async () => {
    for (const [count, prefix] of [
      [4097, ""],
      [2300, "書".repeat(75)],
    ] as const) {
      const frames = Array.from({ length: count }, (_, i) =>
        record(`skills/${prefix}${String(i)}/SKILL.md`),
      );
      vi.mocked(invoke).mockResolvedValueOnce(bundle(...frames));
      await expect(loadDesktopBot(bot, false)).rejects.toThrow("large");
    }
  });

  it("keeps cancellation silent and never echoes native error details", () => {
    expect(problemText("cancelled")).toBeNull();
    expect(problemText("journal")).toMatch(/journal/u);
    expect(problemText("large")).toMatch(/too large/u);
    expect(problemText("database")).toMatch(/Hermes database/u);
    expect(problemText("/private/file")).toEqual(problemText("unavailable"));
  });
});
