import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  desktopImportProblem,
  discoverDesktopBots,
  hasDesktopImport,
  loadDesktopBot,
} from "./desktopImport";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const bot = { id: "hermes", label: "Hermes Agent" };
const encoder = new TextEncoder();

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
});

afterEach(() => {
  delete document.documentElement.dataset["croffleBotImport"];
  vi.mocked(invoke).mockReset();
});

describe("desktop bot discovery", () => {
  it("never invokes a desktop command without the app marker", async () => {
    delete document.documentElement.dataset["croffleBotImport"];
    expect(hasDesktopImport()).toBe(false);
    await expect(discoverDesktopBots()).rejects.toThrow();
    await expect(loadDesktopBot(bot, false)).rejects.toThrow();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("distinguishes both OpenManus installs without loading either", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(["openmanus-hidden", "openmanus"]);
    const found = await discoverDesktopBots();
    expect(found.map((entry) => entry.id)).toEqual([
      "openmanus-hidden",
      "openmanus",
    ]);
    expect(found[0]?.label).not.toEqual(found[1]?.label);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("discover_local_bots");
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
      new ArrayBuffer(0),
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
    expect(desktopImportProblem("cancelled")).toBeNull();
    expect(desktopImportProblem("journal")).toMatch(/close Hermes/iu);
    expect(desktopImportProblem("large")).toMatch(/128 MiB/u);
    expect(desktopImportProblem("/private/file")).toEqual(
      desktopImportProblem("unavailable"),
    );
  });
});
