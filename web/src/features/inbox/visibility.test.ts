import { afterEach, expect, it, vi } from "vitest";

import { setInboxView, watchAlertView } from "./visibility";

const KEY = "fake-device-key-for-tests-only";

afterEach(() => {
  vi.useRealTimers();
});

it("renews a foreground view but releases it on desktop hide, blur and opt-out", async () => {
  vi.useFakeTimers();
  const focus = vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const reports: { tab: string; view: string | null }[] = [];
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (
      path !== "/api/inbox/alerts" ||
      typeof init.body !== "string" ||
      new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`
    ) {
      return Promise.resolve(new Response(null, { status: 401 }));
    }
    reports.push(JSON.parse(init.body) as (typeof reports)[number]);
    return Promise.resolve(Response.json({ ok: true }));
  });
  const leave = setInboxView(KEY, "chat:21");
  const stop = watchAlertView(KEY);
  try {
    await vi.advanceTimersByTimeAsync(25_000);
    window.dispatchEvent(new Event("croffle-hide"));
    await vi.advanceTimersByTimeAsync(60_000);
    window.dispatchEvent(new Event("croffle-show"));
    await vi.advanceTimersByTimeAsync(0);
    focus.mockReturnValue(false);
    window.dispatchEvent(new Event("blur"));
    await vi.advanceTimersByTimeAsync(60_000);
    focus.mockReturnValue(true);
    window.dispatchEvent(new Event("focus"));
  } finally {
    stop();
    leave();
    window.dispatchEvent(new Event("croffle-show"));
  }
  await vi.advanceTimersByTimeAsync(60_000);
  expect(reports.map(({ view }) => view)).toEqual([
    "chat:21",
    "chat:21",
    null,
    "chat:21",
    null,
    "chat:21",
    null,
  ]);
  expect(new Set(reports.map(({ tab }) => tab)).size).toBe(1);
});

it("does not let a late view registration outlive its cleanup or affect a new pairing", async () => {
  vi.useFakeTimers();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const sent: unknown[] = [];
  vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
    if (typeof init.body === "string") sent.push(JSON.parse(init.body));
    return Promise.resolve(Response.json({ ok: true }));
  });
  const stop = watchAlertView(KEY);
  const leave = setInboxView(KEY, "inbox");
  const other = setInboxView("new-pairing", "chat:7");
  leave();
  // Both views changed before the first request could settle.
  expect(sent).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(25_000);
  other();
  stop();
  expect(sent).toMatchObject([{ view: "inbox" }, { view: null }]);
});
