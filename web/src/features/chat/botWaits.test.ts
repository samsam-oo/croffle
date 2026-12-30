import { afterEach, describe, expect, it, vi } from "vitest";

import type { BotReplyPage, Engine } from "../connection";
import { loadBotReply, loadBotWaits } from "../connection/http";
import { readBotReply, type BotWait } from "./botWaits";

const KEY = "ab".repeat(32);
const WAIT: BotWait = {
  handoff_id: 9,
  job_id: 12,
  source_bot_id: 1,
  target_bot_id: 2,
  target_session_id: 20,
  source_turn: 4,
  created_at_ms: 1000,
  source_bot_name: "Scout",
  target_bot_name: "Mochi",
  target_session_title: null,
  target_hidden: true,
  source_rewound: false,
  report_turn: 30,
  ended_at_ms: 2000,
  state: "done",
  phase: "done",
  handoff_state: "done",
  reply_truncated: true,
};

function serve(value: unknown) {
  const fetch = vi.fn(() =>
    Promise.resolve(new Response(JSON.stringify(value))),
  );
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

function engine(
  botReply: NonNullable<Engine["botReply"]>,
): Pick<Engine, "key" | "log" | "botReply"> {
  return { key: KEY, log: 1, botReply };
}

function reply(text = "Original"): BotReplyPage {
  return {
    job_id: WAIT.job_id,
    target_bot_id: WAIT.target_bot_id,
    target_bot_name: WAIT.target_bot_name,
    text,
    offset: 0,
    next: null,
  };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("paired bot waits transport", () => {
  it("uses paired GET, a bounded page and the server's cursor, checking the session", async () => {
    const fetch = serve({
      session_id: 10,
      title: null,
      hidden: false,
      waits: [WAIT],
      next_before: "9:1",
    });
    const controller = new AbortController();
    await expect(
      loadBotWaits(KEY, 10n, "10:0", controller.signal),
    ).resolves.toEqual({
      session_id: 10,
      title: null,
      hidden: false,
      waits: [WAIT],
      next_before: "9:1",
    });
    const [path, init] = fetch.mock.calls[0] as unknown as [
      string,
      RequestInit,
    ];
    expect(path).toBe("/api/bot-waits?session_id=10&limit=100&before=10%3A0");
    expect(init.method).toBe("GET");
    expect(new Headers(init.headers).get("Authorization")).toBe(
      `Bearer ${KEY}`,
    );
    expect(init).toMatchObject({
      cache: "no-store",
      redirect: "error",
      credentials: "same-origin",
    });
    expect(init.signal?.aborted).toBe(false);
    controller.abort();
    expect(init.signal?.aborted).toBe(true);
    await expect(
      loadBotWaits(KEY, 11n, null, new AbortController().signal),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it.each([
    { state: "running" },
    { phase: "unknown" },
    { handoff_state: "waiting" },
    { source_turn: 0 },
    { job_id: Number.MAX_SAFE_INTEGER + 1 },
    { target_hidden: "true" },
    { source_rewound: null },
    { report_turn: 0 },
  ])("refuses invalid job fields %j", async (fields) => {
    serve({
      session_id: 10,
      title: null,
      hidden: false,
      waits: [{ ...WAIT, ...fields }],
      next_before: null,
    });
    await expect(
      loadBotWaits(KEY, 10n, null, new AbortController().signal),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("rejects empty continuing pages and duplicate jobs", async () => {
    for (const waits of [[], [WAIT, WAIT]]) {
      serve({
        session_id: 10,
        title: null,
        hidden: false,
        waits,
        next_before: "9:1",
      });
      await expect(
        loadBotWaits(KEY, 10n, null, new AbortController().signal),
      ).rejects.toMatchObject({ code: "invalid" });
    }
  });

  it("reads reply slices with the same paired transport and byte offset", async () => {
    const value = { ...reply("다음"), offset: 7, next: 13 };
    const fetch = serve(value);
    await expect(
      loadBotReply(KEY, 10n, 12, 7, new AbortController().signal),
    ).resolves.toEqual(value);
    const [path, init] = fetch.mock.calls[0] as unknown as [
      string,
      RequestInit,
    ];
    expect(path).toBe("/api/bot-waits/12/reply?session_id=10&offset=7");
    expect(init.method).toBe("GET");
    expect(new Headers(init.headers).get("Authorization")).toBe(
      `Bearer ${KEY}`,
    );
  });

  it.each([{ job_id: 99 }, { offset: 2 }, { next: 0 }])(
    "rejects a mismatched or nonadvancing reply %j",
    async (fields) => {
      serve({ ...reply(), ...fields });
      await expect(
        loadBotReply(KEY, 10n, 12, 0, new AbortController().signal),
      ).rejects.toMatchObject({ code: "invalid" });
    },
  );
});

describe("readBotReply", () => {
  it("concatenates complete UTF-8 slices and follows next verbatim", async () => {
    const read = vi
      .fn<NonNullable<Engine["botReply"]>>()
      .mockResolvedValueOnce({ ...reply("한🙂"), next: 7 })
      .mockResolvedValueOnce({ ...reply(" 끝"), offset: 7, next: 11 })
      .mockResolvedValueOnce({ ...reply("!"), offset: 11 });
    const source = engine(read);
    const signal = new AbortController().signal;
    await expect(readBotReply(source, 10n, WAIT, signal)).resolves.toBe(
      "한🙂 끝!",
    );
    expect(read.mock.calls.map((call) => call.slice(0, 3))).toEqual([
      [10n, 12, 0],
      [10n, 12, 7],
      [10n, 12, 11],
    ]);
  });

  it.each([
    { state: "waiting" as const },
    { report_turn: null },
    { source_rewound: true },
    { handoff_state: "cancelled" as const },
  ])("does not read unavailable original replies %j", async (fields) => {
    const read = vi.fn<NonNullable<Engine["botReply"]>>();
    await expect(
      readBotReply(
        engine(read),
        10n,
        { ...WAIT, ...fields },
        new AbortController().signal,
      ),
    ).rejects.toMatchObject({ code: "invalid" });
    expect(read).not.toHaveBeenCalled();
  });

  it("aborts between pages and ignores even a late successful page", async () => {
    const controller = new AbortController();
    const read = vi.fn<NonNullable<Engine["botReply"]>>(() => {
      controller.abort();
      return Promise.resolve({ ...reply("not shown"), next: 9 });
    });
    await expect(
      readBotReply(engine(read), 10n, WAIT, controller.signal),
    ).rejects.toMatchObject({ name: "AbortError" });
    expect(read).toHaveBeenCalledTimes(1);
  });

  it("rejects another target's original and nonadvancing pages", async () => {
    for (const fields of [
      { target_bot_id: 7 },
      { job_id: 8 },
      { offset: 1 },
      { next: 0 },
    ]) {
      const read = vi.fn<NonNullable<Engine["botReply"]>>(() =>
        Promise.resolve({ ...reply(), ...fields }),
      );
      await expect(
        readBotReply(engine(read), 10n, WAIT, new AbortController().signal),
      ).rejects.toMatchObject({ code: "invalid" });
    }
  });
});
