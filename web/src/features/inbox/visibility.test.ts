import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import { notifyLive } from "../../liveNotifications";
import {
  setInboxView,
  suppressAlert,
  watchAlertView,
  watchInput,
} from "./visibility";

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

it("counts what a phone app shows, with or without the focus, until it is hidden", async () => {
  document.documentElement.dataset["croffleIos"] = "true";
  onTestFinished(() => {
    document.documentElement.removeAttribute("data-croffle-ios");
  });
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(false);
  const views: unknown[] = [];
  vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
    if (typeof init.body === "string")
      views.push((JSON.parse(init.body) as { view: unknown }).view);
    return Promise.resolve(Response.json({ ok: true }));
  });
  const settle = () => new Promise((done) => setTimeout(done, 0));
  const leave = setInboxView(KEY, "chat:21");
  const stop = watchAlertView(KEY);
  await settle();
  // The keyboard or a sheet of the system takes the focus, not the page.
  window.dispatchEvent(new Event("blur"));
  await settle();
  expect(views).toEqual(["chat:21"]);
  expect(suppressAlert(KEY, "chat:21")).toBe(true);
  expect(suppressAlert(KEY, "chat:22")).toBe(false);

  hidden.mockReturnValue(true);
  document.dispatchEvent(new Event("visibilitychange"));
  await settle();
  expect(views).toEqual(["chat:21", null]);
  stop();
  leave();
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

describe("reports of real input", () => {
  type Listener = (event: object) => void;
  let listeners: { type: string; listener: Listener; signal: AbortSignal }[];
  let reports: unknown[];
  let cleanups: (() => void)[];
  let focus: { mockReturnValue: (focused: boolean) => unknown };

  /** Only the browser makes trusted events, so call what listens for them. */
  function act(type: string, screenX = 0) {
    for (const { listener, signal, ...of } of listeners)
      if (of.type === type && !signal.aborted)
        listener({ type, isTrusted: true, screenX, screenY: 0 });
  }
  function shell() {
    window.dispatchEvent(new Event("croffle-input"));
  }
  function watch(alerts = true) {
    const stop = watchInput(KEY, alerts);
    cleanups.push(stop);
    return stop;
  }
  function show(view: string | null) {
    cleanups.push(setInboxView(KEY, view));
  }
  function take() {
    return reports.splice(0);
  }
  const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);
  const report = (view: string | null, input_ms_ago = 0, computer = true) => ({
    input_ms_ago,
    view,
    computer,
  });

  beforeEach(() => {
    vi.useFakeTimers();
    focus = vi.spyOn(document, "hasFocus").mockReturnValue(true);
    listeners = [];
    reports = [];
    cleanups = [];
    const add = window.addEventListener.bind(window);
    vi.spyOn(window, "addEventListener").mockImplementation(
      (type: string, listener: unknown, options?: unknown) => {
        if (
          typeof options === "object" &&
          options !== null &&
          "signal" in options &&
          options.signal instanceof AbortSignal
        )
          listeners.push({
            type,
            listener: listener as Listener,
            signal: options.signal,
          });
        add(
          type,
          listener as EventListener,
          options as AddEventListenerOptions,
        );
      },
    );
    vi.stubGlobal("fetch", (_path: string, init: RequestInit) => {
      if (typeof init.body === "string") reports.push(JSON.parse(init.body));
      return Promise.resolve(Response.json({ ok: true }));
    });
  });

  afterEach(() => {
    for (const cleanup of cleanups) cleanup();
    document.documentElement.removeAttribute("data-croffle-ios");
    document.documentElement.removeAttribute("data-croffle-android");
    document.documentElement.removeAttribute("data-croffle-desktop");
  });

  it("reports the first input at once, then the latest at most every 15 s and nothing while idle", async () => {
    show("chat:21");
    watch();
    await pass(60_000);
    expect(take()).toEqual([]);
    act("keydown");
    expect(take()).toEqual([report("chat:21")]);
    for (let i = 0; i < 10; i++) {
      await pass(1_000);
      act("wheel");
    }
    expect(take()).toEqual([]);
    await pass(5_000);
    expect(take()).toEqual([report("chat:21", 4_000)]);
    expect(vi.getTimerCount()).toBe(0);
    await pass(600_000);
    expect(take()).toEqual([]);
  });

  it("takes neither scripts' events nor a resting pointer for input", async () => {
    show("chat:21");
    watch();
    window.dispatchEvent(new Event("pointerdown"));
    act("pointermove", 5);
    act("pointermove", 5);
    await pass(60_000);
    expect(take()).toEqual([]);
    act("pointermove", 6);
    expect(take()).toEqual([report("chat:21")]);
  });

  it("confirms each view with the input it had, also after a switch", async () => {
    show("chat:1");
    watch();
    act("keydown");
    await pass(2_000);
    act("keydown");
    show("chat:2");
    await pass(3_000);
    expect(take()).toEqual([report("chat:1")]);
    act("keydown");
    await pass(0);
    expect(take()).toEqual([report("chat:1", 3_000), report("chat:2")]);
    // Without input in the second chat, the first still gets its report.
    show("chat:1");
    act("keydown");
    show("chat:3");
    await pass(20_000);
    expect(take()).toEqual([report("chat:1", 14_000)]);
  });

  it("names no view for input outside the focused page", async () => {
    show("chat:21");
    watch();
    focus.mockReturnValue(false);
    act("wheel");
    await pass(0);
    expect(take()).toEqual([report(null)]);
  });

  it("does not wait 15 s with the first input after something new arrived", async () => {
    show("chat:21");
    watch();
    act("keydown");
    await pass(5_000);
    act("keydown");
    notifyLive(7n);
    await pass(1_000);
    expect(take()).toEqual([report("chat:21")]);
    act("keydown");
    act("keydown");
    await pass(0);
    expect(take()).toEqual([report("chat:21")]);
    act("keydown");
    await pass(5_000);
    expect(take()).toEqual([]);
  });

  it("reports use of other apps, keeping what was seen here, even without timers", async () => {
    document.documentElement.dataset["croffleDesktop"] = "true";
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    show("chat:21");
    watch();
    shell();
    expect(take()).toEqual([report(null)]);
    await pass(0);
    act("keydown");
    await pass(1_000);
    act("keydown");
    expect(take()).toEqual([report("chat:21")]);
    // A hidden webview may not run timers, only the app's script.
    vi.setSystemTime(Date.now() + 15_000);
    shell();
    expect(take()).toEqual([report("chat:21", 15_000)]);
    await pass(0);
    vi.setSystemTime(Date.now() + 15_000);
    shell();
    expect(take()).toEqual([report(null)]);
  });

  it("does not pass off input from before a suspension as recent", async () => {
    show("chat:21");
    watch();
    act("keydown");
    await pass(1_000);
    act("keydown");
    take();
    vi.setSystemTime(Date.now() + 3_600_000);
    await pass(15_000);
    expect(take()).toEqual([]);
  });

  it("sends what waits when the page is hidden", async () => {
    show("chat:21");
    watch();
    act("keydown");
    await pass(1_000);
    act("keydown");
    take();
    vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(take()).toEqual([report("chat:21")]);
  });

  it("never counts a computer without alerts of its own as in use, but confirms views", async () => {
    show("chat:21");
    watch(false);
    shell();
    act("keydown");
    focus.mockReturnValue(false);
    act("wheel");
    await pass(20_000);
    expect(take()).toEqual([report("chat:21", 0, false)]);
  });

  it.each(["croffleIos", "croffleAndroid", "browser"])(
    "never counts a phone (%s) as a computer",
    async (phone) => {
      if (phone !== "browser") document.documentElement.dataset[phone] = "true";
      vi.stubGlobal("matchMedia", () => ({ matches: phone !== "browser" }));
      show(null);
      watch();
      act("touchstart");
      show("inbox");
      act("touchstart");
      await pass(20_000);
      expect(take()).toEqual([report("inbox", 0, false)]);
    },
  );

  it("sends one report at a time and drops a failed one until the next input", async () => {
    let fail: (error: Error) => void = () => undefined;
    const fetch = vi.fn(
      () =>
        new Promise<Response>((_resolve, reject) => {
          fail = reject;
        }),
    );
    vi.stubGlobal("fetch", fetch);
    show("chat:1");
    watch();
    act("keydown");
    show("chat:2");
    act("keydown");
    expect(fetch).toHaveBeenCalledOnce();
    fail(new Error("offline"));
    await pass(0);
    expect(fetch).toHaveBeenCalledTimes(2);
    fail(new Error("offline"));
    await pass(60_000);
    expect(fetch).toHaveBeenCalledTimes(2);
    act("keydown");
    expect(fetch).toHaveBeenCalledTimes(3);
  });

  it("stops with its cleanup", async () => {
    show("chat:21");
    const stop = watch();
    act("keydown");
    await pass(1_000);
    act("keydown");
    take();
    stop();
    act("keydown");
    shell();
    notifyLive(8n);
    expect(vi.getTimerCount()).toBe(0);
    await pass(60_000);
    expect(take()).toEqual([]);
  });
});
