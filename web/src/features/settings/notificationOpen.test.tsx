import { invoke } from "@tauri-apps/api/core";
import {
  act,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Engine } from "../connection";
import { takeNotificationFragment } from "../connection/protocol";
import { navigate } from "../shell/navigation";
import { NotificationFailureCard } from "./NotificationFailureCard";
import { useNotificationOpen } from "./notificationOpen";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const KEY = "fake-device-key-for-tests-only";
const TARGET = { binding: "a".repeat(32), session_id: "21" };
const STALE = "f".repeat(32);
const OPEN = "croffle-notification-open";
const ASKED = "1".repeat(32);

const send = vi.fn<Engine["send"]>();
type TestEngine = Pick<Engine, "key" | "send" | "status">;
const ONLINE: TestEngine = { key: KEY, status: "online", send };
const OFFLINE: TestEngine = { ...ONLINE, status: "offline" };
const UNPAIRED: TestEngine = { ...ONLINE, key: "", status: "unpaired" };

beforeEach(() => {
  send.mockReset().mockReturnValue(true);
  vi.mocked(invoke).mockReset().mockResolvedValue(null);
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => {
      if (
        path !== "/api/notifications/binding" ||
        init.method !== "GET" ||
        new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`
      ) {
        return Promise.resolve(new Response(null, { status: 401 }));
      }
      return Promise.resolve(Response.json({ binding: TARGET.binding }));
    }),
  );
});

describe("opening a notification", () => {
  it.each(["ios", "android", "mac", "windows"] as const)(
    "takes the %s launch click once, then follows native taps and activation",
    async (platform) => {
      navigate("settings", "notifications");
      vi.mocked(invoke).mockResolvedValueOnce(TARGET);
      const view = renderHook(
        (engine: TestEngine) => useNotificationOpen(engine, platform, null),
        { initialProps: OFFLINE, wrapper: StrictMode },
      );
      expect(invoke).not.toHaveBeenCalled();
      view.rerender(ONLINE);
      await waitFor(() => {
        expect(location.pathname).toBe("/chats/21");
      });
      // The click, then an empty queue.
      expect(vi.mocked(invoke).mock.calls).toEqual([
        ["notification_open"],
        ["notification_open"],
      ]);
      for (const [event, session_id] of [
        [OPEN, "12"],
        ["focus", "11"],
        ["visibilitychange", "7"],
      ] as const) {
        vi.mocked(invoke).mockResolvedValueOnce({ ...TARGET, session_id });
        const source = event === "visibilitychange" ? document : window;
        source.dispatchEvent(
          new CustomEvent(event, { detail: { ...TARGET, session_id: "999" } }),
        );
        await waitFor(() => {
          expect(location.pathname).toBe(`/chats/${session_id}`);
        });
      }
    },
  );

  it.each([
    ["ios", TARGET.binding],
    ["android", TARGET.binding],
    ["android", STALE],
    ["mac", TARGET.binding],
    ["windows", TARGET.binding],
    ["web", TARGET.binding],
    ["web", STALE],
  ] as const)(
    "shows the channel approvals over the open chat for a click on %s (%s)",
    async (platform, binding) => {
      navigate("chat", "11");
      navigate("settings", "notifications");
      const target = { binding, session_id: "0" };
      if (platform !== "web") vi.mocked(invoke).mockResolvedValueOnce(target);
      const link = platform === "web" ? `${binding}:0` : null;
      renderHook(() => useNotificationOpen(ONLINE, platform, link));
      await act(async () => {
        await new Promise((done) => {
          setTimeout(done, 0);
        });
      });
      expect(fetch).toHaveBeenCalledOnce();
      expect(location.pathname).toBe(
        binding === STALE ? "/settings/notifications" : "/chats/11",
      );
      expect(send).not.toHaveBeenCalled();
    },
  );

  it.each(["web", "mac", "windows"] as const)(
    "only opens a bound Inbox on %s, even if given an inline response",
    async (platform) => {
      navigate("chat", "7");
      navigate("settings", "notifications");
      const target = { ...TARGET, session_id: "inbox" };
      if (platform !== "web") {
        vi.mocked(invoke).mockResolvedValueOnce({
          ...target,
          response: { type: "reply", text: "Do not send" },
        });
      }
      renderHook(() =>
        useNotificationOpen(ONLINE, platform, `${TARGET.binding}:inbox`),
      );
      await waitFor(() => {
        expect(location.pathname).toBe("/chats/inbox");
      });
      expect(send).not.toHaveBeenCalled();
    },
  );

  it.each(["android", "mac", "windows"] as const)(
    "never trusts a %s click left over from another pairing",
    async (platform) => {
      navigate("chat", "11");
      vi.mocked(invoke).mockResolvedValueOnce({ ...TARGET, binding: STALE });
      renderHook(() => useNotificationOpen(ONLINE, platform, null));
      await waitFor(() => {
        expect(fetch).toHaveBeenCalledOnce();
      });
      expect(location.pathname).toBe("/chats/11");
    },
  );

  it("only opens a chat on Android, even with response fields", async () => {
    vi.mocked(invoke).mockResolvedValueOnce({
      ...TARGET,
      response: { type: "reply", text: "Not a quick action" },
    });
    renderHook(() => useNotificationOpen(ONLINE, "android", null));
    await waitFor(() => {
      expect(location.pathname).toBe("/chats/21");
    });
    expect(send).not.toHaveBeenCalled();
  });

  it.each([TARGET.binding, STALE])(
    "consumes a new window's fragment before pairing and validates %s",
    async (binding) => {
      window.history.replaceState(null, "", `/#notification=${binding}:21`);
      const link = takeNotificationFragment();
      expect(location.hash).toBe("");
      const view = renderHook(
        (engine: TestEngine) => useNotificationOpen(engine, "web", link),
        { initialProps: UNPAIRED, wrapper: StrictMode },
      );
      expect(fetch).not.toHaveBeenCalled();
      view.rerender(ONLINE);
      await act(async () => {
        await Promise.resolve();
      });
      expect(location.pathname).toBe(
        binding === TARGET.binding ? "/chats/21" : "/",
      );
    },
  );

  it("accepts a bound chat from the worker, not a URL, malformed ID or stale binding", async () => {
    const worker = new EventTarget();
    vi.stubGlobal("navigator", { serviceWorker: worker });
    renderHook(() => useNotificationOpen(ONLINE, "web", null));
    const click = async (session_id: string, binding: string) => {
      await act(async () => {
        worker.dispatchEvent(
          new MessageEvent("message", {
            data: {
              type: OPEN,
              binding,
              session_id,
              url: "https://other.example.com/",
              response: { type: "reply", text: "Not from the app" },
            },
          }),
        );
        await Promise.resolve();
      });
    };
    await click("21/../../settings", TARGET.binding);
    await click("9223372036854775808", TARGET.binding);
    expect(fetch).not.toHaveBeenCalled();
    await click("21", STALE);
    expect(location.pathname).toBe("/");
    await click("21", TARGET.binding);
    expect(location.pathname).toBe("/chats/21");
    expect(send).not.toHaveBeenCalled();
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("replying from a system notification", () => {
  /** What waits in the app; each call takes the oldest. */
  let waiting: unknown[] = [];
  const reply = (text: string, target = TARGET) => ({
    ...target,
    response: { type: "reply", text },
  });

  function Page({ engine = ONLINE }: { readonly engine?: TestEngine }) {
    return (
      <NotificationFailureCard {...useNotificationOpen(engine, "mac", null)} />
    );
  }

  function wake() {
    window.dispatchEvent(
      new CustomEvent(OPEN, { detail: reply("Not from the app") }),
    );
  }

  /** Lets everything already answered run to its end. */
  async function settle() {
    await act(async () => {
      await new Promise((done) => {
        setTimeout(done, 0);
      });
    });
  }

  beforeEach(() => {
    waiting = [];
    navigate("chat", "7");
    vi.mocked(invoke).mockImplementation(() =>
      Promise.resolve(waiting.shift() ?? null),
    );
  });

  it("sends every waiting reply once and in order, leaving the open chat", async () => {
    waiting = [
      reply("First"),
      reply("Second", { ...TARGET, session_id: "22" }),
      reply("Third"),
    ];
    render(<Page />, { wrapper: StrictMode });
    wake();
    window.dispatchEvent(new Event("focus"));
    await settle();
    expect(send.mock.calls).toEqual([
      [21n, "First"],
      [22n, "Second"],
      [21n, "Third"],
    ]);
    waiting = [reply("Fourth")];
    wake();
    wake();
    await settle();
    expect(send).toHaveBeenCalledTimes(4);
    expect(send).toHaveBeenLastCalledWith(21n, "Fourth");
    expect(location.pathname).toBe("/chats/7");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("takes a reply queued behind a click", async () => {
    waiting = [{ ...TARGET, session_id: "12" }, reply("Hi")];
    render(<Page />);
    await settle();
    expect(location.pathname).toBe("/chats/12");
    expect(send).toHaveBeenCalledExactlyOnceWith(21n, "Hi");
  });

  it("keeps a reply taken as the connection drops until it is back", async () => {
    let hand: (value: unknown) => void = () => undefined;
    vi.mocked(invoke).mockReturnValueOnce(
      new Promise((resolve) => {
        hand = resolve;
      }),
    );
    const view = render(<Page />);
    await settle();
    view.rerender(<Page engine={OFFLINE} />);
    hand(reply("Hi"));
    await settle();
    expect(send).not.toHaveBeenCalled();
    view.rerender(<Page />);
    await settle();
    expect(send).toHaveBeenCalledExactlyOnceWith(21n, "Hi");
  });

  it("answers the exact question, also with no", async () => {
    const posted: unknown[] = [];
    const answers = vi.fn((path: string, init: RequestInit) => {
      if (path !== "/api/asking") {
        return Promise.resolve(Response.json({ binding: TARGET.binding }));
      }
      if (init.method === "POST") {
        posted.push(JSON.parse(init.body as string));
        return Promise.resolve(Response.json({ ok: true }));
      }
      return Promise.resolve(
        Response.json({
          requests: [
            {
              request_id: ASKED,
              session_id: TARGET.session_id,
              bot_id: "1",
              turn: "1",
              expires_at_ms: 1,
              prompt: {
                title: "Trip",
                questions: [{ id: "go", type: "boolean", title: "Go on?" }],
              },
            },
          ],
        }),
      );
    });
    vi.stubGlobal("fetch", answers);
    waiting = [
      {
        ...TARGET,
        response: { type: "answer", request_id: ASKED, value: false },
      },
    ];
    render(<Page />);
    await settle();
    expect(posted).toEqual([
      {
        request_id: ASKED,
        status: "answered",
        answers: { go: { state: "answered", value: false } },
      },
    ]);
    expect(send).not.toHaveBeenCalled();
  });

  it("tells that a reply of an earlier pairing was not sent, and opens nothing", async () => {
    const user = userEvent.setup();
    waiting = [reply("private words", { ...TARGET, binding: STALE })];
    render(<Page />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Reply not sent",
    );
    expect(document.body).not.toHaveTextContent("private words");
    await user.click(screen.getByRole("button", { name: "Open chat" }));
    await settle();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(send).not.toHaveBeenCalled();
    expect(location.pathname).toBe("/chats/7");
  });

  it("never sends a reply over a pairing made during the check", async () => {
    let answer: (value: Response) => void = () => undefined;
    vi.mocked(fetch).mockReturnValueOnce(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    waiting = [reply("Hi")];
    const view = render(<Page />);
    await settle();
    view.rerender(<Page engine={{ ...ONLINE, key: "another-fake-key" }} />);
    answer(Response.json({ binding: TARGET.binding }));
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(send).not.toHaveBeenCalled();
  });

  it("shows each failure until closed, opens its chat and never retries", async () => {
    const user = userEvent.setup();
    send.mockReturnValue(false);
    waiting = [
      reply("One"),
      {
        ...TARGET,
        response: { type: "answer", request_id: "1", value: true },
      },
    ];
    const view = render(<Page />);
    expect(await screen.findByRole("alert")).toBeVisible();
    await settle();
    send.mockReturnValue(true);
    view.rerender(<Page engine={OFFLINE} />);
    view.rerender(<Page />);
    wake();
    await settle();
    expect(send).toHaveBeenCalledOnce();
    await user.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.getByRole("alert")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Open chat" }));
    await waitFor(() => {
      expect(location.pathname).toBe("/chats/21");
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(send).toHaveBeenCalledOnce();
  });
});
