import { invoke } from "@tauri-apps/api/core";
import {
  act,
  render,
  renderHook,
  screen,
  waitFor,
  within,
  type RenderHookResult,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { notifyInboxItem, notifyLive } from "../../liveNotifications";
import { openOverHttp, openSecurely } from "../../test/origin";
import { openOptions, pickOption } from "../../test/select";
import type { ChatRoom } from "../connection";
import { RpcError } from "../connection/rpc";
import type { Item } from "../inbox/api";
import { ChatNotifications } from "../inbox/preferences";
import { setInboxView } from "../inbox/visibility";
import { useUnreadBadge } from "../roster/useUnread";
import { NotificationsPage } from "./NotificationsPage";
import { useNotifications, type Notifications } from "./useNotifications";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  isTauri: () => false,
}));

/** Not a real key or real tokens. */
const KEY = "fake-device-key-for-tests-only";
const GATEWAY = "https://gateway.example.com";
const FIRST = `s1.${"1".repeat(64)}`;
const SECOND = `s1.${"2".repeat(64)}`;
const BINDING = "c".repeat(32);
const PREVIEW_KEY = "d".repeat(64);
const LAN_ORIGIN = `http://${[192, 168, 1, 42].join(".")}:8080`;
const QUESTION = {
  binding: BINDING,
  session_id: "21",
  kind: "answer_needed",
  title: "Research · Question",
  body: "Which day works best?",
};

const INBOX = {
  binding: BINDING,
  session_id: "inbox",
  kind: "answer_needed",
  title: "Croffle",
  body: "Open your Inbox to see what’s new.",
};

const MENTION: Item = {
  id: "mention:7",
  kind: "mention",
  title: "Private title",
  body: "Private message",
  at: 1,
  count: 1,
  pending: false,
  read: false,
  room: "a".repeat(32),
  session: null,
  cursor: null,
  target: null,
  sender: null,
  chat: null,
  unread: 1,
  action: null,
};

type Action = "enable" | "disable" | "sync" | "renew";

/** The engine: what it holds for this device, and what it was sent. */
const engine = {
  gateway: GATEWAY as string | null,
  token: null as string | null,
  /** Fails every request. */
  down: false,
  /** Every token or null posted to it, in order. */
  posted: [] as unknown[],
  registrations: [] as unknown[],
  binding: BINDING,
  previewRequests: [] as unknown[],
  preview: QUESTION as unknown,
  choices: [] as unknown[],
  replies: false,
  scheduled: false,
  important: true,
  security: false,
  phoneAfter: 3 as unknown,
  chats: new Map<string, string>(),
  /** Whether it says that it can send a test, and what it answers to one. */
  offersTest: true,
  outcome: { result: "sent", generic: false } as unknown,
  tests: [] as unknown[],
  /** How the last test went, as it tells a phone that had left. */
  tested: null as unknown,
};

const badge = vi.fn<(args: unknown) => Promise<void>>();

/** The app: its registration, and why it refuses an action. */
const phone = {
  token: null as string | null,
  /** The token the next registration gets. */
  next: FIRST,
  refuses: {} as Partial<Record<Action, string>>,
  /** Settled before a registration is answered, when set. */
  hold: null as Promise<void> | null,
  /** Every action asked of it, in order. */
  asked: [] as Action[],
};

async function answerPhone(action: Action): Promise<unknown> {
  phone.asked.push(action);
  // Off comes first, whatever the gateway answers then.
  if (action === "disable") phone.token = null;
  const registers =
    action === "enable" || (action === "renew" && phone.token !== null);
  if (registers) await phone.hold;
  const refusal = phone.refuses[action];
  if (refusal !== undefined) {
    // The app rejects with a bare word, not an `Error`.
    return vi.fn<() => Promise<unknown>>().mockRejectedValue(refusal)();
  }
  if (registers) phone.token = phone.next;
  return { send_token: phone.token };
}

function answerEngine(path: string, init: RequestInit): Response {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return new Response(`{"error":"invalid"}`, { status: 400 });
  }
  if (engine.down) {
    return new Response(`{"error":"unavailable"}`, { status: 503 });
  }
  if (path === "/api/notifications/security") {
    if (typeof init.body === "string") {
      const change = JSON.parse(init.body) as { enabled: boolean };
      engine.security = change.enabled;
    }
    return Response.json({ enabled: engine.security });
  }
  if (path === "/api/notifications/binding" && init.method === "GET") {
    return Response.json({ binding: engine.binding });
  }
  if (path === "/api/notifications/test" && typeof init.body === "string") {
    engine.tests.push(JSON.parse(init.body));
    const { result } = engine.outcome as { result: string };
    if (result === "gone") engine.token = null;
    return Response.json(engine.outcome);
  }
  if (path === "/api/notifications/preview" && typeof init.body === "string") {
    engine.previewRequests.push(JSON.parse(init.body));
    return Response.json(engine.preview);
  }
  if (path === "/api/inbox/alerts") {
    if (typeof init.body === "string") {
      const change = JSON.parse(init.body) as Record<string, unknown>;
      if ("view" in change) return Response.json({ ok: true });
      engine.choices.push(change);
      const { chat, mode, important, replies, scheduled, legacy } = change;
      if ("phone_after" in change) engine.phoneAfter = change["phone_after"];
      if (typeof chat === "string" && typeof mode === "string") {
        if (mode === "default") engine.chats.delete(chat);
        else engine.chats.set(chat, mode);
      }
      if (typeof important === "boolean") engine.important = important;
      if (typeof replies === "boolean") engine.replies = replies;
      if (typeof scheduled === "boolean") engine.scheduled = scheduled;
      if (legacy === true && engine.choices.length === 1) {
        engine.replies = true;
        engine.scheduled = true;
      }
    }
    return Response.json({
      replies: engine.replies,
      scheduled: engine.scheduled,
      important: engine.important,
      phone_after: engine.phoneAfter,
      chats: Object.fromEntries(engine.chats),
    });
  }
  if (path !== "/api/notifications") {
    return new Response(null, { status: 404 });
  }
  if (init.method === "POST" && typeof init.body === "string") {
    const registration = JSON.parse(init.body) as { send_token: string | null };
    engine.registrations.push(registration);
    const { send_token: token } = registration;
    engine.posted.push(token);
    engine.token = token;
  }
  return new Response(
    JSON.stringify({
      gateway: engine.gateway,
      enabled: engine.token !== null,
      ...(engine.offersTest ? { test: true } : {}),
      ...(engine.tested === null ? {} : { tested: engine.tested }),
    }),
  );
}

function Page({
  deviceKey = KEY,
  online = true,
}: {
  readonly deviceKey?: string;
  readonly online?: boolean;
}) {
  return (
    <NotificationsPage
      notifications={useNotifications(deviceKey, online)}
      engineKey={deviceKey}
      online={online}
      events={undefined}
    />
  );
}

/** The switch, once this device was checked. */
function toggle() {
  return screen.findByRole("switch", {
    name: "Notify this device",
  });
}

/** This device registered and the engine holding its token. */
function turnedOn() {
  phone.token = FIRST;
  engine.token = FIRST;
}

beforeEach(() => {
  Object.assign(engine, {
    gateway: GATEWAY,
    token: null,
    down: false,
    posted: [],
    registrations: [],
    binding: BINDING,
    previewRequests: [],
    preview: QUESTION,
    choices: [],
    replies: false,
    scheduled: false,
    important: true,
    security: false,
    phoneAfter: 3,
    chats: new Map(),
    offersTest: true,
    outcome: { result: "sent", generic: false },
    tests: [],
    tested: null,
  });
  Object.assign(phone, {
    token: null,
    next: FIRST,
    refuses: {},
    hold: null,
    asked: [],
  });
  document.documentElement.dataset["croffleIos"] = "true";
  badge.mockReset().mockResolvedValue(undefined);
  vi.mocked(invoke)
    .mockReset()
    .mockImplementation((command, args) => {
      if (command === "notification_key") return Promise.resolve(PREVIEW_KEY);
      if (command === "set_unread_count") return badge(args);
      const { action, gateway } = args as { action: Action; gateway: string };
      expect(command).toBe(
        document.documentElement.dataset["croffleAndroid"] === "true"
          ? "android_notifications"
          : "ios_notifications",
      );
      expect(gateway).toBe(action === "disable" ? "" : GATEWAY);
      return answerPhone(action);
    });
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) =>
      Promise.resolve(answerEngine(path, init)),
    ),
  );
});

afterEach(() => {
  document.documentElement.removeAttribute("data-croffle-ios");
  document.documentElement.removeAttribute("data-croffle-android");
  document.documentElement.removeAttribute("data-croffle-mac");
  document.documentElement.removeAttribute("data-croffle-windows");
  localStorage.clear();
});

const chats = new Map<number, ChatRoom>();
const counts = new Map<number, number>();

function useBadge(unread: number) {
  const notifications = useNotifications(KEY, true);
  useUnreadBadge(notifications.appBadge, chats, counts, [
    {
      id: "one",
      title: "Chat",
      avatar: "",
      summary: "",
      search: "",
      pending: false,
      unread,
    },
  ]);
  return notifications;
}

describe("unread messages on the app icon", () => {
  it.each(["ios", "android"])(
    "syncs on %s only when opted in, including an unchanged total on resume",
    async (platform) => {
      if (platform === "android") {
        document.documentElement.removeAttribute("data-croffle-ios");
        document.documentElement.dataset["croffleAndroid"] = "true";
      }
      const { result } = renderHook(useBadge, { initialProps: 123 });
      await waitFor(() => {
        expect(result.current.on).toBe(false);
      });
      expect(badge).toHaveBeenCalledExactlyOnceWith({ count: 0 });
      act(() => {
        result.current.choose(true);
      });
      await waitFor(() => {
        expect(badge).toHaveBeenLastCalledWith({ count: 123 });
      });
      badge.mockClear();
      document.dispatchEvent(new Event("visibilitychange"));
      await waitFor(() => {
        expect(badge).toHaveBeenCalledExactlyOnceWith({ count: 123 });
      });
      act(() => {
        result.current.choose(false);
      });
      await waitFor(() => {
        expect(badge).toHaveBeenLastCalledWith({ count: 0 });
        expect(result.current.on).toBe(false);
      });
      expect(phone.asked).toEqual(["renew", "enable", "disable"]);
    },
  );

  it("clears on resume when permission was withdrawn despite the opt-in", async () => {
    turnedOn();
    phone.refuses = { sync: "denied" };
    const { result } = renderHook(useBadge, { initialProps: 8 });
    await waitFor(() => {
      expect(result.current.problem).toBe("denied");
    });
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => {
      expect(badge.mock.calls).toEqual([[{ count: 0 }], [{ count: 0 }]]);
    });
    expect(phone.asked).toEqual(["sync"]);
  });

  it("clears after a slow write, discarding older counts even on failure", async () => {
    turnedOn();
    const view = renderHook(useBadge, { initialProps: 0 });
    await waitFor(() => {
      expect(view.result.current.on).toBe(true);
    });
    badge.mockClear();
    badge.mockImplementationOnce(async () => {
      view.rerender(2);
      await Promise.resolve();
      view.unmount();
      throw new Error("Command not found");
    });
    view.rerender(1);
    await waitFor(() => {
      expect(badge.mock.calls).toEqual([[{ count: 1 }], [{ count: 0 }]]);
    });
  });

  it("never sends counts to a browser even with tab alerts on", async () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    localStorage.setItem("croffle.tab-notifications", "true");
    const { result } = renderHook(useBadge, { initialProps: 3 });
    await waitFor(() => {
      expect(result.current.on).toBe(true);
    });
    window.dispatchEvent(new Event("focus"));
    await Promise.resolve();
    expect(invoke).not.toHaveBeenCalled();
  });
});

it("says what each kind of notification is, and lists the key reads last", async () => {
  render(<Page />);
  const kinds = within(
    screen.getByRole("region", { name: "Notifications to receive" }),
  );
  await waitFor(() => {
    expect(kinds.getAllByRole("switch")).toHaveLength(4);
  });
  const switches = kinds.getAllByRole("switch");
  expect(switches.at(-1)).toHaveAccessibleName("Security · key-read alerts");
  for (const hint of [
    "Approval requests, questions, and work that failed.",
    "Notify you when a bot reads a key from the Vault.",
  ]) {
    expect(kinds.getByText(hint)).toBeVisible();
  }
  // The test is a setting of this device, with its button at the end.
  const device = within(screen.getByRole("region", { name: "This device" }));
  expect(
    device.getByText("Check that notifications reach this device."),
  ).toBeVisible();
  expect(
    device.getByRole("button", { name: "Send a test notification" }),
  ).toHaveTextContent("Send");
});

describe("turning notifications on and off", () => {
  it("hands the app's token to the engine and keeps it nowhere", async () => {
    openSecurely("https://engine.example.com");
    const user = userEvent.setup();
    render(<Page />);
    const control = await toggle();
    expect(control).not.toBeChecked();
    expect(phone.asked).toEqual(["renew"]);

    await user.click(control);
    await waitFor(() => {
      expect(control).toBeEnabled();
    });
    expect(control).toBeChecked();
    expect(phone.asked).toEqual(["renew", "enable"]);
    expect(engine.registrations).toEqual([
      { send_token: FIRST, push_only: true, preview_key: PREVIEW_KEY },
    ]);
    expect(invoke).toHaveBeenCalledWith("notification_key", {
      binding: BINDING,
    });
    expect(document.body.innerHTML).not.toContain(PREVIEW_KEY);
    expect(document.body.innerHTML).not.toContain(FIRST);
    expect(localStorage).toHaveLength(0);
  });

  it.each(["http://engine.example.com:8080", LAN_ORIGIN])(
    "keeps push generic at %s without the native HTTP preview signal",
    async (origin) => {
      openOverHttp(origin);
      turnedOn();
      render(<Page />);
      expect(await toggle()).toBeChecked();
      expect(engine.registrations).toEqual([
        { send_token: FIRST, push_only: true },
      ]);
      expect(fetch).not.toHaveBeenCalledWith(
        "/api/notifications/binding",
        expect.anything(),
      );
      expect(invoke).toHaveBeenCalledExactlyOnceWith("ios_notifications", {
        action: "sync",
        gateway: GATEWAY,
      });
    },
  );

  it.each(["enable", "sync", "renew"])(
    "shares the preview key on private HTTP when iOS signals support during %s",
    async (action) => {
      openOverHttp(LAN_ORIGIN);
      const user = userEvent.setup();
      if (action === "sync") turnedOn();
      const approved = { send_token: FIRST, http_preview: true };
      if (action !== "enable")
        vi.mocked(invoke).mockResolvedValueOnce(approved);
      render(<Page />);
      const control = await toggle();
      if (action === "enable") {
        vi.mocked(invoke).mockResolvedValueOnce(approved);
        await user.click(control);
      }
      await waitFor(() => {
        expect(control).toBeChecked();
      });
      expect(invoke).toHaveBeenCalledWith("ios_notifications", {
        action,
        gateway: GATEWAY,
      });
      expect(invoke).toHaveBeenCalledWith("notification_key", {
        binding: BINDING,
      });
      expect(engine.registrations).toEqual([
        { send_token: FIRST, push_only: true, preview_key: PREVIEW_KEY },
      ]);
    },
  );

  it.each([
    { platform: "ios", flag: "true" },
    { platform: "android", flag: true },
  ])(
    "rejects invalid HTTP preview signals on $platform",
    async ({ platform, flag }) => {
      openOverHttp(LAN_ORIGIN);
      if (platform === "android") {
        document.documentElement.removeAttribute("data-croffle-ios");
        document.documentElement.dataset["croffleAndroid"] = "true";
      }
      turnedOn();
      vi.mocked(invoke).mockResolvedValueOnce({
        send_token: FIRST,
        http_preview: flag,
      });
      render(<Page />);
      expect(await toggle()).toBeChecked();
      expect(engine.registrations).toEqual([
        { send_token: FIRST, push_only: true },
      ]);
      expect(fetch).not.toHaveBeenCalledWith(
        "/api/notifications/binding",
        expect.anything(),
      );
    },
  );

  it("keeps generic delivery on an older app without a key command", async () => {
    turnedOn();
    vi.mocked(invoke)
      .mockResolvedValueOnce({ send_token: FIRST })
      .mockRejectedValueOnce(new Error("Command not found"));
    render(<Page />);
    expect(await toggle()).toBeChecked();
    expect(engine.registrations).toEqual([
      { send_token: FIRST, push_only: true },
    ]);
  });

  it("keeps Apple delivery generic if the pairing binding is invalid", async () => {
    openSecurely("https://engine.example.com");
    engine.binding = "invalid";
    turnedOn();
    render(<Page />);
    expect(await toggle()).toBeChecked();
    expect(engine.registrations).toEqual([
      { send_token: FIRST, push_only: true },
    ]);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("ios_notifications", {
      action: "sync",
      gateway: GATEWAY,
    });
  });

  it("explains a refused permission and tries again", async () => {
    const user = userEvent.setup();
    phone.refuses = { enable: "denied" };
    render(<Page />);
    await user.click(await toggle());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Allow notifications for Croffle in the Settings app.",
    );
    expect(await toggle()).not.toBeChecked();
    expect(engine.posted).toEqual([]);

    phone.refuses = {};
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(engine.posted).toEqual([FIRST]);
    });
    expect(await toggle()).toBeChecked();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("offers no retry for a gateway the app is not built for", async () => {
    const user = userEvent.setup();
    phone.refuses = { enable: "mismatch" };
    render(<Page />);
    await user.click(await toggle());
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Try again" }),
    ).not.toBeInTheDocument();
  });

  it("ends the registration that the engine did not take", async () => {
    const user = userEvent.setup();
    render(<Page />);
    const control = await toggle();
    engine.down = true;
    await user.click(control);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not turn on notifications.",
    );
    expect(control).not.toBeChecked();
    expect(phone.asked).toEqual(["renew", "enable", "disable"]);
  });

  it("turns off on the phone and the engine", async () => {
    const user = userEvent.setup();
    turnedOn();
    render(<Page />);
    const control = await toggle();
    expect(control).toBeChecked();
    await user.click(control);
    await waitFor(() => {
      expect(control).not.toBeChecked();
      expect(control).toBeEnabled();
    });
    expect(phone.token).toBeNull();
    expect(engine.token).toBeNull();
    expect(engine.registrations.at(-1)).toEqual({ send_token: null });
  });

  it("turns off without the engine, which hears of it on the next connection", async () => {
    const user = userEvent.setup();
    turnedOn();
    const view = render(<Page />);
    const control = await toggle();
    view.rerender(<Page online={false} />);
    engine.down = true;
    await user.click(control);
    await waitFor(() => {
      expect(control).not.toBeChecked();
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(engine.token).toBe(FIRST);

    engine.down = false;
    view.rerender(<Page />);
    await waitFor(() => {
      expect(engine.token).toBeNull();
    });
    expect(phone.asked).not.toContain("enable");
  });

  it("is off while the gateway still has to be told, and tells it again", async () => {
    const user = userEvent.setup();
    turnedOn();
    phone.refuses = { disable: "unavailable" };
    render(<Page />);
    const control = await toggle();
    await user.click(control);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Notifications are off, but",
    );
    expect(control).not.toBeChecked();

    phone.refuses = {};
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(control).not.toBeChecked();
  });

  it("can turn off what it could never check", async () => {
    const user = userEvent.setup();
    turnedOn();
    engine.down = true;
    render(<Page />);
    const device = within(screen.getByRole("region", { name: "This device" }));
    expect(await device.findByRole("alert")).toHaveTextContent(
      "Could not check",
    );
    await user.click(screen.getByRole("button", { name: "Turn off" }));
    await waitFor(() => {
      expect(phone.token).toBeNull();
    });

    engine.down = false;
    await user.click(await device.findByRole("button", { name: "Try again" }));
    await waitFor(async () => {
      expect(await toggle()).toBeEnabled();
    });
    expect(await toggle()).not.toBeChecked();
    expect(engine.token).toBeNull();
  });
});

describe("keeping the registration", () => {
  it("never turns itself on", async () => {
    const view = render(<Page />);
    await toggle();
    view.rerender(<Page online={false} />);
    view.rerender(<Page />);
    await waitFor(() => {
      expect(phone.asked).toEqual(["renew", "renew"]);
    });
    expect(await toggle()).not.toBeChecked();
    expect(engine.posted).toEqual([]);
  });

  it("hands over a token the app replaced, at each connection", async () => {
    turnedOn();
    const view = render(<Page />);
    await waitFor(() => {
      expect(engine.posted).toEqual([FIRST]);
    });
    view.rerender(<Page online={false} />);
    phone.token = SECOND;
    view.rerender(<Page />);
    await waitFor(() => {
      expect(engine.posted).toEqual([FIRST, SECOND]);
    });
    expect(phone.asked).toEqual(["sync", "sync"]);
  });

  it("registers anew, once, after the engine dropped a dead token", async () => {
    phone.token = FIRST;
    phone.next = SECOND;
    render(<Page />);
    expect(await toggle()).toBeChecked();
    expect(phone.asked).toEqual(["renew"]);
    expect(engine.posted).toEqual([SECOND]);
  });

  it("registers once when the connection returns during a renewal", async () => {
    let release: () => void = () => undefined;
    phone.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    phone.token = FIRST;
    phone.next = SECOND;
    const view = render(<Page />);
    await waitFor(() => {
      expect(phone.asked).toEqual(["renew"]);
    });
    view.rerender(<Page online={false} />);
    view.rerender(<Page />);
    release();
    await waitFor(() => {
      expect(phone.asked).toEqual(["renew", "sync"]);
      expect(engine.posted).toEqual([SECOND, SECOND]);
    });
  });

  it("never hands over the dead token when registering anew fails", async () => {
    const user = userEvent.setup();
    phone.token = FIRST;
    phone.next = SECOND;
    phone.refuses = { renew: "unavailable" };
    render(<Page />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "could not register again",
    );
    expect(engine.posted).toEqual([]);

    phone.refuses = {};
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(engine.posted).toEqual([SECOND]);
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("turns off at the engine when iOS withdrew the permission", async () => {
    engine.token = FIRST;
    render(<Page />);
    expect(await toggle()).not.toBeChecked();
    expect(engine.posted).toEqual([null]);
  });

  it("leaves the engine as it is while the app cannot tell", async () => {
    const user = userEvent.setup();
    turnedOn();
    phone.refuses = { sync: "unavailable" };
    render(<Page />);
    expect(await toggle()).toBeChecked();
    expect(engine.posted).toEqual([]);

    phone.refuses = {};
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(engine.posted).toEqual([FIRST]);
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("hands no token over once the device was unpaired meanwhile", async () => {
    const user = userEvent.setup();
    let release: () => void = () => undefined;
    phone.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    const view = render(<Page />);
    await user.click(await toggle());
    view.rerender(<Page deviceKey="" online={false} />);
    release();
    await waitFor(() => {
      expect(phone.token).toBe(FIRST);
    });
    await new Promise((done) => {
      setTimeout(done, 0);
    });
    expect(engine.posted).toEqual([]);
  });
});

describe("without push delivery", () => {
  it("says so on an engine without a gateway and asks the app nothing", async () => {
    engine.gateway = null;
    render(<Page />);
    expect(await screen.findByText("Not set up")).toBeVisible();
    expect(
      screen.queryByRole("switch", { name: "Notify this device" }),
    ).not.toBeInTheDocument();
    expect(phone.asked).toEqual([]);
  });

  it("cannot be turned on in an app from before notifications", async () => {
    phone.refuses = { renew: "Command ios_notifications not found" };
    render(<Page />);
    expect(await toggle()).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent("Update it.");
  });

  it("remembers an HTTP tab choice without registering or asking for permission", async () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    const requestPermission = vi.fn();
    vi.stubGlobal("Notification", { requestPermission });
    const user = userEvent.setup();
    const view = render(<Page />);
    expect(await toggle()).not.toBeChecked();
    await user.click(await toggle());
    view.unmount();
    render(<Page />);
    expect(await toggle()).toBeChecked();
    expect(Object.entries(localStorage)).toEqual([
      ["croffle.tab-notifications", "enabled"],
    ]);
    await user.click(await toggle());
    expect(localStorage).toHaveLength(0);
    expect(engine.registrations).toEqual([]);
    expect(engine.previewRequests).toEqual([]);
    expect(phone.asked).toEqual([]);
    expect(requestPermission).not.toHaveBeenCalled();
  });
});

describe("a test notification", () => {
  const TEST = { name: "Send a test notification" };
  const ALERT = {
    kind: "answer_needed",
    title: "Croffle",
    body: "This is a test. This device can get notifications.",
    binding: BINDING,
    sessionId: "inbox",
  };

  async function press() {
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", TEST));
  }

  function on(platform: "Android" | "Mac" | "Windows") {
    document.documentElement.removeAttribute("data-croffle-ios");
    document.documentElement.dataset[`croffle${platform}`] = "true";
  }

  /** A desktop app that has notifications on and answers an alert so. */
  function desktop(show: () => Promise<unknown>) {
    vi.mocked(invoke).mockImplementation((command) => {
      if (command === "macos_notify" || command === "windows_notify")
        return show();
      return Promise.resolve(
        command === "windows_notifications"
          ? true
          : { send_token: null, local: true },
      );
    });
  }

  it.each(["iPhone", "Android"])(
    "asks to leave the %s app, then says only that it was sent",
    async (platform) => {
      if (platform === "Android") on(platform);
      turnedOn();
      const answered = Promise.withResolvers<Response>();
      vi.stubGlobal("fetch", (path: string, init: RequestInit) =>
        path === "/api/notifications/test"
          ? answered.promise
          : Promise.resolve(answerEngine(path, init)),
      );
      render(<Page />);
      expect(await toggle()).toBeChecked();
      await press();
      expect(screen.getByRole("status")).toHaveTextContent(
        "Go to the home screen now.",
      );
      expect(screen.getByRole("button", TEST)).toBeDisabled();
      await act(async () => {
        answered.resolve(Response.json({ result: "sent", generic: false }));
        await answered.promise;
      });
      await waitFor(() => {
        expect(screen.getByRole("status")).toHaveTextContent(
          "If you went to the home screen and saw nothing",
        );
      });
      expect(screen.getByRole("button", TEST)).toBeEnabled();
    },
  );

  it.each(["iPhone", "Android"])(
    "shows the test in the %s app to someone who stays, in place of the dropped push",
    async (platform) => {
      if (platform === "Android") on(platform);
      turnedOn();
      const { result } = renderHook(() => useNotifications(KEY, true));
      await waitFor(() => {
        expect(result.current.on).toBe(true);
      });
      vi.mocked(fetch).mockClear();
      act(() => {
        result.current.sendTest();
      });
      // Nothing else first: the user may be gone before an answer.
      expect(vi.mocked(fetch).mock.calls.map(([path]) => path)).toEqual([
        "/api/notifications/test",
      ]);
      await waitFor(() => {
        expect(result.current.test).toEqual({ result: "sent" });
      });
      const { sessionId, ...alert } = ALERT;
      expect(result.current.banner).toEqual({
        ...alert,
        session_id: sessionId,
      });
    },
  );

  it.each([
    [{ result: "sent", generic: false }, { result: "sent" }],
    [{ result: "refused" }, { result: "refused" }],
  ])(
    "tells %j once the user is back from the home screen",
    async (tested, shown) => {
      turnedOn();
      const { result, rerender } = renderHook(
        (online: boolean) => useNotifications(KEY, online),
        { initialProps: true },
      );
      await waitFor(() => {
        expect(result.current.on).toBe(true);
      });
      const answer = vi.fn((path: string, init: RequestInit) =>
        path === "/api/notifications/test"
          ? Promise.reject(new RpcError("disconnected"))
          : Promise.resolve(answerEngine(path, init)),
      );
      vi.stubGlobal("fetch", answer);
      await act(async () => {
        result.current.sendTest();
        await Promise.resolve();
      });
      rerender(false);
      expect(result.current.test).toEqual({ result: "sending" });

      // Back before the engine sent it, which the first answer shows.
      vi.useFakeTimers({ shouldAdvanceTime: true });
      try {
        rerender(true);
        await act(() => vi.advanceTimersByTimeAsync(100));
        expect(result.current.test).toEqual({ result: "sending" });
        engine.tested = tested;
        await act(() => vi.advanceTimersByTimeAsync(3_000));
        expect(result.current.test).toEqual(shown);
        // It was not seen in the app, so the system showed it.
        expect(result.current.banner).toBeNull();
      } finally {
        vi.useRealTimers();
      }
    },
  );

  it("tells when the phone can only show a general alert", async () => {
    turnedOn();
    engine.outcome = { result: "sent", generic: true };
    render(<Page />);
    expect(await toggle()).toBeChecked();
    await press();
    await waitFor(() => {
      expect(screen.getByRole("status")).toHaveTextContent("“Answer needed”");
    });
    expect(engine.tests).toEqual([{ web: false }]);
  });

  it.each([
    [{ result: "not_configured" }, "This engine has no notification gateway."],
    [{ result: "not_enabled" }, "Turn on “Notify this device” first."],
    [{ result: "refused" }, "The push service refused it."],
    [{ result: "unavailable" }, "busy or could not be reached"],
    [{ result: "too_soon", retry_after: 21 }, "Try again in 21 seconds."],
    [{ result: "too_soon", retry_after: 0 }, "Could not confirm"],
    [{ result: "something new" }, "Could not confirm"],
  ])("explains %j", async (outcome, text) => {
    turnedOn();
    engine.outcome = outcome;
    render(<Page />);
    expect(await toggle()).toBeChecked();
    await press();
    expect(await screen.findByRole("alert")).toHaveTextContent(text);
  });

  it("registers the device again once the push service dropped it", async () => {
    turnedOn();
    engine.outcome = { result: "gone" };
    phone.next = SECOND;
    render(<Page />);
    expect(await toggle()).toBeChecked();
    await press();
    expect(await screen.findByRole("alert")).toHaveTextContent("had expired");
    await waitFor(() => {
      expect(engine.token).toBe(SECOND);
    });
    expect(phone.asked).toEqual(["sync", "renew"]);
    expect(screen.getByRole("alert")).toHaveTextContent("had expired");
  });

  it("never calls an engine that does not offer it", async () => {
    turnedOn();
    engine.offersTest = false;
    render(<Page />);
    expect(await toggle()).toBeChecked();
    await press();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Update the engine",
    );
    expect(engine.tests).toEqual([]);
  });

  it("does not ask the engine while offline or without permission", async () => {
    turnedOn();
    const view = render(<Page />);
    expect(await toggle()).toBeChecked();
    view.rerender(<Page online={false} />);
    await press();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Connect to the engine first.",
    );
    view.unmount();

    phone.refuses = { sync: "denied" };
    render(<Page />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Allow notifications for Croffle",
    );
    await press();
    expect(
      await screen.findByText(
        "Not sent. This device does not allow notifications from Croffle.",
      ),
    ).toBeVisible();
    expect(engine.tests).toEqual([]);
  });

  it.each([
    ["Mac", "macos_notify"],
    ["Windows", "windows_notify"],
  ] as const)(
    "uses the %s app's own alerts, without the engine's push",
    async (platform, command) => {
      on(platform);
      desktop(() => Promise.resolve());
      render(<Page />);
      expect(await toggle()).toBeChecked();
      await press();
      await waitFor(() => {
        expect(screen.getByRole("status")).toHaveTextContent(
          "Test handed to this computer.",
        );
      });
      expect(invoke).toHaveBeenLastCalledWith(command, ALERT);
      expect(engine.tests).toEqual([]);
    },
  );

  it.each([
    ["denied", "System Settings → Notifications"],
    ["unavailable", "Could not confirm"],
    ["Command not found", "Could not confirm"],
  ])("explains a Mac that answers %s", async (fault, text) => {
    on("Mac");
    desktop(vi.fn<() => Promise<unknown>>().mockRejectedValue(fault));
    render(<Page />);
    expect(await toggle()).toBeChecked();
    await press();
    expect(await screen.findByRole("alert")).toHaveTextContent(text);
  });

  it("shows its notice in an open tab only when notices are on", async () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    const { result } = renderHook(() => useNotifications(KEY, true));
    act(() => {
      result.current.sendTest();
    });
    await waitFor(() => {
      expect(result.current.test).toEqual({ result: "not_enabled" });
    });
    expect(result.current.banner).toBeNull();
    act(() => {
      result.current.choose(true);
      result.current.sendTest();
    });
    await waitFor(() => {
      expect(result.current.test).toEqual({ result: "local" });
    });
    const { sessionId, ...alert } = ALERT;
    expect(result.current.banner).toEqual({ ...alert, session_id: sessionId });
    expect(engine.tests).toEqual([]);
  });
});

describe("Inbox preferences", () => {
  it("keeps a new opt-in separate from categories and saves only the changed category", async () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    const user = userEvent.setup();
    render(<Page />);
    await user.click(await toggle());
    const replies = await screen.findByRole("switch", { name: "Replies" });
    const scheduled = screen.getByRole("switch", { name: "Scheduled replies" });
    const important = screen.getByRole("switch", {
      name: "Important activity",
    });
    expect(important).toBeChecked();
    expect(replies).not.toBeChecked();
    expect(scheduled).not.toBeChecked();
    await user.click(replies);
    await waitFor(() => {
      expect(replies).toBeChecked();
    });
    await user.click(important);
    await waitFor(() => {
      expect(important).not.toBeChecked();
    });
    engine.down = true;
    await user.click(scheduled);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not save",
    );
    expect(scheduled).not.toBeChecked();
    expect(replies).toBeChecked();
    expect(engine.choices).toEqual([{ replies: true }, { important: false }]);
    expect(await toggle()).toBeChecked();
  });

  it("shows and changes how long phones wait, whatever the device", async () => {
    turnedOn();
    engine.phoneAfter = 5;
    const user = userEvent.setup();
    render(<Page />);
    const select = await screen.findByRole("combobox", {
      name: "Notify phone after",
    });
    expect(select).toHaveTextContent("5 minutes");
    const options = await openOptions(user, select);
    expect(options.map(({ textContent }) => textContent)).toEqual([
      "1 minute",
      "3 minutes",
      "5 minutes",
      "10 minutes",
    ]);
    await pickOption(user, select, "10 minutes");
    await waitFor(() => {
      expect(select).toHaveTextContent("10 minutes");
      expect(select).toBeEnabled();
    });
    engine.down = true;
    await pickOption(user, select, "1 minute");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not save",
    );
    expect(select).toHaveTextContent("10 minutes");
    expect(engine.choices).toEqual([{ phone_after: 10 }]);
  });

  it.each([undefined, null, 0, 2, 3.5, "3"])(
    "refuses preferences whose phone wait is %j",
    async (minutes) => {
      turnedOn();
      engine.phoneAfter = minutes;
      render(<Page />);
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Could not load notification settings",
      );
      expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    },
  );

  it("preserves a pre-Inbox HTTP opt-in without resetting later choices", async () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    localStorage.setItem("croffle.tab-notifications", "true");
    const view = render(<Page />);
    const replies = await screen.findByRole("switch", { name: "Replies" });
    await waitFor(() => {
      expect(replies).toBeChecked();
      expect(
        screen.getByRole("switch", { name: "Scheduled replies" }),
      ).toBeChecked();
    });
    await userEvent.click(replies);
    await waitFor(() => {
      expect(replies).not.toBeChecked();
    });
    view.unmount();
    render(<Page />);
    expect(
      await screen.findByRole("switch", { name: "Replies" }),
    ).not.toBeChecked();
    expect(engine.choices).toEqual([{ legacy: true }, { replies: false }]);
  });

  it.each(["chat:21", `room:${"c".repeat(32)}`])(
    "changes and clears an override for %s without opting in",
    async (chat) => {
      const user = userEvent.setup();
      engine.chats.set(chat, "muted");
      render(<ChatNotifications engineKey={KEY} chat={chat} />);
      await user.click(
        screen.getByRole("button", { name: "Chat notifications" }),
      );
      expect(await screen.findByRole("radio", { name: "Muted" })).toBeChecked();
      for (const name of ["Always", "Default"]) {
        const radio = screen.getByRole("radio", { name });
        await user.click(radio);
        await waitFor(() => {
          expect(radio).toBeChecked();
        });
      }
      expect(engine.choices).toEqual([
        { chat, mode: "always" },
        { chat, mode: "default" },
      ]);
      expect(phone.asked).toEqual([]);
    },
  );
});

describe.each(["Ios", "Android"])("an open %s app", (app) => {
  const hidden = vi.fn(() => false);

  beforeEach(() => {
    document.documentElement.removeAttribute("data-croffle-ios");
    document.documentElement.dataset[`croffle${app}`] = "true";
    hidden.mockReturnValue(false);
    vi.spyOn(document, "hidden", "get").mockImplementation(hidden);
    // A web view has no focus before the first tap in it.
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
  });

  async function opened() {
    const { result } = renderHook(() => useNotifications(KEY, true));
    await waitFor(() => {
      expect(phone.asked).not.toEqual([]);
      expect(result.current.on).not.toBeNull();
    });
    return async (tell: () => void) => {
      await act(async () => {
        tell();
        await new Promise((done) => setTimeout(done, 0));
      });
      return result.current.banner;
    };
  }

  it("shows what comes in another chat or place, since the system drops its push", async () => {
    turnedOn();
    const deliver = await opened();
    const leave = setInboxView(KEY, "chat:21");
    try {
      const elsewhere = { ...QUESTION, session_id: "22" };
      engine.preview = QUESTION;
      expect(
        await deliver(() => {
          notifyLive(1n);
        }),
      ).toBeNull();
      engine.preview = elsewhere;
      expect(
        await deliver(() => {
          notifyLive(2n);
        }),
      ).toEqual(elsewhere);
      engine.preview = INBOX;
      expect(
        await deliver(() => {
          notifyInboxItem(KEY, MENTION);
        }),
      ).toEqual(INBOX);
    } finally {
      leave();
    }
    engine.preview = QUESTION;
    expect(
      await deliver(() => {
        notifyLive(3n);
      }),
    ).toEqual(QUESTION);
  });

  it("leaves it to the push once the user has left, and shows none while off", async () => {
    turnedOn();
    const deliver = await opened();
    hidden.mockReturnValue(true);
    expect(
      await deliver(() => {
        notifyLive(1n);
      }),
    ).toBeNull();
    hidden.mockReturnValue(false);

    phone.token = null;
    engine.token = null;
    phone.asked = [];
    engine.previewRequests = [];
    const off = await opened();
    await off(() => {
      notifyInboxItem("other-pairing", MENTION);
    });
    expect(engine.previewRequests).toEqual([]);
  });
});

describe("the banner of an open tab", () => {
  const numbered = (cursor: number) => ({
    ...QUESTION,
    body: `Question ${String(cursor)}`,
  });

  function openTab() {
    document.documentElement.removeAttribute("data-croffle-ios");
    localStorage.setItem("croffle.tab-notifications", "true");
    const view = renderHook((key: string) => useNotifications(key, true), {
      initialProps: KEY,
    });
    const deliver = async (cursor: number, preview: unknown) => {
      engine.preview = preview;
      await act(async () => {
        notifyLive(BigInt(cursor));
        await new Promise((done) => {
          setTimeout(done, 0);
        });
      });
      return view.result.current.banner;
    };
    return { view, deliver };
  }

  /** The alert shown now. */
  function shown({ result }: RenderHookResult<Notifications, string>) {
    const { banner } = result.current;
    if (banner === null) throw new Error("no banner");
    return banner;
  }

  it("suppresses the focused chat and Inbox, not other chats or background windows", async () => {
    const focus = vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const { deliver } = openTab();
    const leave = setInboxView(KEY, "chat:21");
    try {
      expect(await deliver(1, QUESTION)).toBeNull();
      expect(await deliver(2, { ...QUESTION, session_id: "22" })).toMatchObject(
        {
          session_id: "22",
        },
      );
      focus.mockReturnValue(false);
      expect(await deliver(3, QUESTION)).toEqual(QUESTION);
      focus.mockReturnValue(true);
      const close = setInboxView(KEY, "inbox");
      try {
        await deliver(4, numbered(4));
        expect(engine.previewRequests).toEqual([
          { cursor: "1" },
          { cursor: "2" },
          { cursor: "3" },
        ]);
      } finally {
        close();
      }
    } finally {
      leave();
    }
  });

  it("looks up only another room’s occurrence, never forwarding feed text or accepting a quick action", async () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const { view } = openTab();
    const leave = setInboxView(KEY, `room:${"a".repeat(32)}`);
    try {
      engine.preview = INBOX;
      notifyInboxItem(KEY, MENTION);
      notifyInboxItem("other-pairing", { ...MENTION, room: "b".repeat(32) });
      expect(engine.previewRequests).toEqual([]);
      const elsewhere = { ...MENTION, room: "b".repeat(32) };
      notifyInboxItem(KEY, elsewhere);
      await waitFor(() => {
        expect(view.result.current.banner).toEqual(INBOX);
      });
      expect(engine.previewRequests).toEqual([{ item: MENTION.id }]);
      act(() => {
        view.result.current.dismiss(shown(view));
      });
      engine.preview = {
        ...INBOX,
        question: { request_id: "1".repeat(32), mode: "text" },
      };
      await act(async () => {
        notifyInboxItem(KEY, { ...elsewhere, id: "mention:8" });
        await Promise.resolve();
      });
      expect(view.result.current.banner).toBeNull();
    } finally {
      leave();
    }
  });

  it("keeps the current alert until an Inbox item has a preview", async () => {
    const { view, deliver } = openTab();
    await deliver(1, numbered(1));
    const first = shown(view);
    engine.preview = { error: "invalid" };
    await act(async () => {
      notifyInboxItem(KEY, MENTION);
      await Promise.resolve();
    });
    expect(shown(view)).toBe(first);
    engine.preview = INBOX;
    notifyInboxItem(KEY, { ...MENTION, id: "mention:8" });
    await waitFor(() => {
      expect(shown(view)).toEqual(INBOX);
    });
    expect(await deliver(4, numbered(4))).toEqual(numbered(4));
  });

  it("takes only a whole question, approval or schedule mark that fits its kind", async () => {
    const { deliver } = openTab();
    const question = { request_id: "1".repeat(32), mode: "text" };
    const reply = { ...QUESTION, kind: "reply_finished" };
    const valid = [
      { ...QUESTION, question },
      { ...QUESTION, approval: true },
      { ...QUESTION, approval: true, session_id: "0" },
      { ...QUESTION, session_id: "0" },
      { ...reply, scheduled: true },
      reply,
    ];
    const invalid = [
      { ...QUESTION, question: { ...question, request_id: "1" } },
      { ...QUESTION, question: { ...question, mode: "form" } },
      { ...QUESTION, scheduled: true },
      { ...reply, question },
      { ...reply, scheduled: false },
      { ...QUESTION, approval: false },
      { ...QUESTION, approval: true, question },
      { ...reply, session_id: "0" },
      { ...QUESTION, session_id: "0", question },
      { ...reply, approval: true },
      { ...reply, approval: true, session_id: "0" },
    ];
    let cursor = 0;
    for (const preview of valid) {
      expect(await deliver(++cursor, preview)).toEqual(preview);
    }
    for (const preview of invalid) {
      expect(await deliver(++cursor, preview)).toBeNull();
    }
  });

  it("keeps an alert with a draft and then shows only the latest one", async () => {
    const { view, deliver } = openTab();
    await deliver(1, numbered(1));
    const first = shown(view);
    act(() => {
      view.result.current.hold(first, true);
    });
    expect(await deliver(2, numbered(2))).toBe(first);
    expect(await deliver(3, numbered(3))).toBe(first);
    act(() => {
      view.result.current.hold(first, false);
    });
    const third = shown(view);
    expect(third).toEqual(numbered(3));
    // A send that ends late closes nothing newer.
    act(() => {
      view.result.current.dismiss(first);
      view.result.current.hold(first, true);
    });
    expect(shown(view)).toBe(third);
    expect(await deliver(4, numbered(4))).toEqual(numbered(4));
    const fourth = shown(view);
    act(() => {
      view.result.current.hold(fourth, true);
    });
    await deliver(5, numbered(5));
    act(() => {
      view.result.current.dismiss(fourth);
    });
    expect(shown(view)).toEqual(numbered(5));
    act(() => {
      view.result.current.dismiss(shown(view));
    });
    expect(view.result.current.banner).toBeNull();
  });

  it.each(["opting out", "another pairing"])(
    "drops the draft's alert and the waiting one on %s",
    async (reason) => {
      const { view, deliver } = openTab();
      await deliver(1, numbered(1));
      const first = shown(view);
      act(() => {
        view.result.current.hold(first, true);
      });
      await deliver(2, numbered(2));
      if (reason === "opting out") {
        act(() => {
          view.result.current.choose(false);
        });
        expect(view.result.current.banner).toBeNull();
        act(() => {
          view.result.current.choose(true);
        });
      } else {
        view.rerender("another-fake-key");
        expect(view.result.current.banner).toBeNull();
        view.rerender(KEY);
      }
      act(() => {
        view.result.current.dismiss(first);
      });
      expect(view.result.current.banner).toBeNull();
      // The hold is gone too: each later alert replaces the one before.
      await deliver(3, numbered(3));
      expect(await deliver(4, numbered(4))).toEqual(numbered(4));
    },
  );
});

describe("the Android app", () => {
  const changed = "croffle-push-token-changed";

  beforeEach(() => {
    openSecurely("https://engine.example.com");
    document.documentElement.removeAttribute("data-croffle-ios");
    document.documentElement.dataset["croffleAndroid"] = "true";
  });

  it("explains a denial, retries explicitly and shares only the paired registration", async () => {
    const user = userEvent.setup();
    const requestPermission = vi.fn();
    vi.stubGlobal("Notification", { requestPermission });
    phone.refuses = { enable: "denied" };
    render(<Page />);
    const control = await toggle();
    expect(control).not.toBeChecked();
    expect(invoke).toHaveBeenCalledExactlyOnceWith("android_notifications", {
      action: "renew",
      gateway: GATEWAY,
    });
    await user.click(control);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Android Settings → Apps → Croffle → Notifications",
    );
    expect(control).not.toBeChecked();
    expect(engine.posted).toEqual([]);

    phone.refuses = {};
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(control).toBeEnabled();
    });
    expect(control).toBeChecked();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(engine.registrations).toEqual([
      { send_token: FIRST, push_only: true, preview_key: PREVIEW_KEY },
    ]);
    expect(invoke).toHaveBeenCalledWith("notification_key", {
      binding: BINDING,
    });
    expect(localStorage).toHaveLength(0);
    expect(document.body.innerHTML).not.toContain(FIRST);
    expect(document.body.innerHTML).not.toContain(PREVIEW_KEY);
    await user.click(control);
    await waitFor(() => {
      expect(engine.token).toBeNull();
    });
    expect(phone.asked).toEqual(["renew", "enable", "enable", "disable"]);
    expect(requestPermission).not.toHaveBeenCalled();
    expect(fetch).not.toHaveBeenCalledWith(
      "/api/notifications/web",
      expect.anything(),
    );
  });

  it("syncs a rotated token from the app, never from the wake event", async () => {
    turnedOn();
    const view = render(<Page />);
    expect(await toggle()).toBeChecked();
    phone.token = SECOND;
    window.dispatchEvent(
      new CustomEvent(changed, { detail: { send_token: "not a token" } }),
    );
    await waitFor(() => {
      expect(engine.posted).toEqual([FIRST, SECOND]);
    });
    expect(phone.asked).toEqual(["sync", "sync"]);
    expect(engine.registrations.at(-1)).toEqual({
      send_token: SECOND,
      push_only: true,
      preview_key: PREVIEW_KEY,
    });

    view.rerender(<Page online={false} />);
    vi.mocked(fetch).mockClear();
    await act(async () => {
      window.dispatchEvent(new Event(changed));
      await Promise.resolve();
    });
    expect(fetch).not.toHaveBeenCalled();
    view.rerender(<Page />);
    await waitFor(() => {
      expect(engine.posted).toEqual([FIRST, SECOND, SECOND]);
    });
    expect(phone.asked).toEqual(["sync", "sync", "sync"]);
  });

  it("drops a rotation if the pairing ends while the preview key is pending", async () => {
    turnedOn();
    const view = render(<Page />);
    expect(await toggle()).toBeChecked();
    vi.mocked(invoke)
      .mockResolvedValueOnce({ send_token: SECOND })
      .mockImplementationOnce(() => {
        view.rerender(<Page online={false} deviceKey="" />);
        return Promise.resolve(PREVIEW_KEY);
      });
    window.dispatchEvent(new Event(changed));
    await screen.findByRole("button", { name: "Turn off" });
    expect(engine.posted).toEqual([FIRST]);
  });

  it("refuses a raw push token instead of registering it", async () => {
    const user = userEvent.setup();
    phone.next = "not-a-gateway-token:fake";
    render(<Page />);
    const control = await toggle();
    await user.click(control);
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(control).not.toBeChecked();
    expect(engine.posted).toEqual([]);
    expect(document.body.innerHTML).not.toContain(phone.next);
  });

  it("does not offer Web Push when the engine has no gateway", async () => {
    engine.gateway = null;
    render(<Page />);
    expect(await screen.findByText("Not set up")).toBeVisible();
    expect(
      screen.queryByRole("switch", { name: "Notify this device" }),
    ).not.toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("the Windows app", () => {
  beforeEach(() => {
    document.documentElement.removeAttribute("data-croffle-ios");
    document.documentElement.dataset["croffleWindows"] = "true";
    let enabled = false;
    vi.mocked(invoke).mockImplementation((command, args) => {
      if (command === "set_unread_count") return badge(args);
      if (command === "windows_notify") return Promise.resolve();
      if (command !== "windows_notifications")
        return Promise.reject(new Error("Unexpected command"));
      const { action } = args as { action: Action };
      if (action !== "sync") enabled = action === "enable";
      return Promise.resolve(enabled);
    });
  });

  it("opts in only this pairing, delivers live previews and clears the badge on disable", async () => {
    const view = renderHook(useBadge, { initialProps: 12 });
    await waitFor(() => {
      expect(view.result.current.on).toBe(false);
    });
    notifyLive(1n);
    expect(engine.previewRequests).toEqual([]);
    expect(view.result.current.appBadge).toBe(false);
    act(() => {
      view.result.current.choose(true);
    });
    await waitFor(() => {
      expect(badge).toHaveBeenLastCalledWith({ count: 12 });
    });
    expect(invoke).toHaveBeenCalledWith("windows_notifications", {
      action: "enable",
      binding: BINDING,
    });
    expect(engine.choices).toEqual([{ legacy: false }]);

    engine.preview = { ...QUESTION, binding: "a".repeat(32) };
    notifyLive(2n);
    engine.preview = { ...QUESTION, title: "x".repeat(97) };
    notifyLive(3n);
    engine.preview = QUESTION;
    notifyLive(4n);
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith("windows_notify", {
        kind: QUESTION.kind,
        title: QUESTION.title,
        body: QUESTION.body,
        binding: BINDING,
        sessionId: QUESTION.session_id,
      });
    });
    engine.preview = INBOX;
    notifyInboxItem(KEY, MENTION);
    await waitFor(() => {
      expect(invoke).toHaveBeenLastCalledWith("windows_notify", {
        kind: INBOX.kind,
        title: INBOX.title,
        body: INBOX.body,
        binding: BINDING,
        sessionId: INBOX.session_id,
      });
    });
    act(() => {
      view.result.current.choose(false);
    });
    await waitFor(() => {
      expect(view.result.current.on).toBe(false);
      expect(badge).toHaveBeenLastCalledWith({ count: 0 });
    });
    notifyLive(5n);
    expect(engine.previewRequests).toEqual([
      { cursor: "2" },
      { cursor: "3" },
      { cursor: "4" },
      { item: MENTION.id },
    ]);
    expect(
      vi
        .mocked(invoke)
        .mock.calls.filter(([command]) => command === "windows_notify"),
    ).toHaveLength(2);
    expect(engine.registrations).toEqual([]);
    expect(fetch).not.toHaveBeenCalledWith(
      "/api/notifications",
      expect.anything(),
    );
    expect(fetch).not.toHaveBeenCalledWith(
      "/api/notifications/web",
      expect.anything(),
    );
    expect(localStorage).toHaveLength(0);
  });

  it("explains a Windows denial and checks again without enabling push", async () => {
    const user = userEvent.setup();
    vi.mocked(invoke).mockRejectedValueOnce("denied").mockResolvedValue(true);
    render(<Page />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Windows Settings → System → Notifications",
    );
    notifyLive(1n);
    expect(engine.previewRequests).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(invoke).toHaveBeenLastCalledWith("windows_notifications", {
      action: "sync",
      binding: BINDING,
    });
    expect(await toggle()).toBeChecked();
    expect(engine.registrations).toEqual([]);
  });
});

describe("the Mac app", () => {
  beforeEach(() => {
    document.documentElement.removeAttribute("data-croffle-ios");
    document.documentElement.dataset["croffleMac"] = "true";
  });

  it.each([null, GATEWAY])(
    "supports local alerts without a shared gateway (engine: %s)",
    async (gateway) => {
      engine.gateway = gateway;
      let enabled = false;
      vi.mocked(invoke).mockImplementation((command, args) => {
        if (command === "macos_notify") return Promise.resolve();
        const { action } = args as { action: Action };
        if (action === "enable") enabled = true;
        if (action === "disable") enabled = false;
        return Promise.resolve(
          enabled ? { send_token: null, local: true } : { send_token: null },
        );
      });
      const user = userEvent.setup();
      const view = render(<Page />);
      const control = await toggle();
      expect(control).not.toBeChecked();
      notifyLive(1n);
      expect(invoke).toHaveBeenCalledExactlyOnceWith("macos_notifications", {
        action: gateway === null ? "sync" : "renew",
        gateway: gateway ?? "",
      });
      await user.click(control);
      await waitFor(() => {
        expect(control).toBeEnabled();
      });
      expect(control).toBeChecked();
      expect(engine.posted).toEqual([]);

      view.unmount();
      render(<Page />);
      expect(await toggle()).toBeChecked();
      notifyLive(2n);
      await waitFor(() => {
        expect(invoke).toHaveBeenLastCalledWith("macos_notify", {
          kind: "answer_needed",
          sessionId: "21",
          binding: BINDING,
          title: QUESTION.title,
          body: QUESTION.body,
        });
      });
      expect(engine.previewRequests).toEqual([{ cursor: "2" }]);
      expect(fetch).not.toHaveBeenCalledWith(
        "/api/notifications/binding",
        expect.anything(),
      );
      await user.click(await toggle());
      await waitFor(async () => {
        expect(await toggle()).not.toBeChecked();
      });
      vi.mocked(invoke).mockClear();
      notifyLive(1n);
      expect(invoke).not.toHaveBeenCalled();
      expect(engine.previewRequests).toEqual([{ cursor: "2" }]);
    },
  );

  it("syncs the preview key on private HTTP when macOS signals support", async () => {
    openOverHttp(LAN_ORIGIN);
    turnedOn();
    vi.mocked(invoke).mockResolvedValueOnce({
      send_token: FIRST,
      http_preview: true,
    });
    render(<Page />);
    expect(await toggle()).toBeChecked();
    expect(invoke).toHaveBeenCalledWith("macos_notifications", {
      action: "sync",
      gateway: GATEWAY,
    });
    expect(invoke).toHaveBeenCalledWith("notification_key", {
      binding: BINDING,
    });
    expect(engine.registrations).toEqual([
      { send_token: FIRST, preview_key: PREVIEW_KEY },
    ]);
  });

  it("shows the question and bound chat on a Mac even when Apple push is generic", async () => {
    openOverHttp();
    const user = userEvent.setup();
    vi.mocked(invoke).mockImplementation((command, args) => {
      if (command === "macos_notify") return Promise.resolve();
      const { action } = args as { action: Action };
      return answerPhone(action);
    });
    render(<Page />);
    await user.click(await toggle());
    await waitFor(() => {
      expect(engine.token).toBe(FIRST);
    });
    expect(invoke).toHaveBeenCalledWith("macos_notifications", {
      action: "enable",
      gateway: GATEWAY,
    });
    expect(engine.registrations).toEqual([{ send_token: FIRST }]);
    notifyLive(3n);
    await waitFor(() => {
      expect(invoke).toHaveBeenLastCalledWith("macos_notify", {
        kind: "answer_needed",
        sessionId: "21",
        binding: BINDING,
        title: QUESTION.title,
        body: QUESTION.body,
      });
    });
    await user.click(await toggle());
    await waitFor(() => {
      expect(engine.token).toBeNull();
    });
    expect(phone.token).toBeNull();
  });

  it("hands the app what its reply and answer buttons need", async () => {
    vi.mocked(invoke).mockImplementation((command) =>
      Promise.resolve(
        command === "macos_notify" ? null : { send_token: null, local: true },
      ),
    );
    render(<Page />);
    expect(await toggle()).toBeChecked();
    const text = { title: QUESTION.title, body: QUESTION.body };
    const question = { request_id: "1".repeat(32), mode: "boolean" };
    const reply = { ...QUESTION, kind: "reply_finished", scheduled: true };
    for (const [cursor, preview, extra] of [
      [6n, { ...QUESTION, question }, { kind: "answer_needed", question }],
      [7n, reply, { kind: "reply_finished", scheduled: true }],
    ] as const) {
      engine.preview = preview;
      notifyLive(cursor);
      await waitFor(() => {
        expect(vi.mocked(invoke).mock.lastCall).toStrictEqual([
          "macos_notify",
          { ...text, ...extra, sessionId: "21", binding: BINDING },
        ]);
      });
    }
  });

  it("keeps alerting when an older app refuses a channel approval", async () => {
    vi.mocked(invoke).mockImplementation((command, args) => {
      if (command !== "macos_notify") {
        return Promise.resolve({ send_token: null, local: true });
      }
      const { sessionId } = args as { sessionId: string };
      return sessionId === "0"
        ? vi.fn<() => Promise<unknown>>().mockRejectedValue("denied")()
        : Promise.resolve();
    });
    render(<Page />);
    expect(await toggle()).toBeChecked();
    const approval = { ...QUESTION, approval: true };
    const { kind, title, body } = QUESTION;
    const passed = { kind, title, body, binding: BINDING, approval: true };
    for (const [cursor, session_id] of [
      [8n, "0"],
      [9n, "21"],
    ] as const) {
      engine.preview = { ...approval, session_id };
      notifyLive(cursor);
      await waitFor(() => {
        expect(vi.mocked(invoke).mock.lastCall).toStrictEqual([
          "macos_notify",
          { ...passed, sessionId: session_id },
        ]);
      });
      await act(async () => {
        await new Promise((done) => {
          setTimeout(done, 0);
        });
      });
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    }
  });

  it("explains revoked Mac permission and checks it again without enabling", async () => {
    engine.gateway = null;
    vi.mocked(invoke)
      .mockRejectedValueOnce("denied")
      .mockResolvedValue({ send_token: null, local: true });
    const user = userEvent.setup();
    render(<Page />);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "System Settings → Notifications",
    );
    expect(await toggle()).toBeChecked();
    notifyLive(4n);
    expect(invoke).toHaveBeenCalledOnce();
    expect(engine.previewRequests).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(invoke).toHaveBeenLastCalledWith("macos_notifications", {
      action: "sync",
      gateway: "",
    });
    notifyLive(5n);
    await waitFor(() => {
      expect(invoke).toHaveBeenLastCalledWith("macos_notify", {
        kind: "answer_needed",
        sessionId: "21",
        binding: BINDING,
        title: QUESTION.title,
        body: QUESTION.body,
      });
    });
  });
});
