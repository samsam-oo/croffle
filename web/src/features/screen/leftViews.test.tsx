import { create } from "@bufbuild/protobuf";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { mediaTarget } from "../../test/socket";
import { Input } from "../../ui";
import { applyLocal } from "../chat/manageLocal";
import type { Bot, ChatEvent, Engine, NodeInfo } from "../connection";
import { navigate, useRouteParam } from "../shell/navigation";
import { useLeftViews } from "./leftViews";
import { BROWSER, SCREEN } from "./scopes";
import { ScreenPanel } from "./ScreenPanel";

const MINUTE = 60_000;
/** After this long without use the engine ends a view. */
const INACTIVE = 10 * MINUTE;
/** An unpinned view stays this long after the turns that used it. */
const LINGER = 30_000;
/** The engine's clock is behind this device's. */
const SKEW = 7 * MINUTE;

/** The engine's side of a view, which accepts it when told to. */
class FakeSocket {
  static instances: FakeSocket[] = [];
  binaryType = "blob";
  #onopen: (() => void) | null = null;
  #opening: (() => void) | null = null;
  get onopen() {
    return this.#onopen;
  }
  set onopen(value: (() => void) | null) {
    this.#onopen = value;
    if (value !== null) this.#opening = value;
  }
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: (() => void) | null = null;
  readonly sent: unknown[] = [];
  closed = false;
  readonly url: string;

  constructor(url: string) {
    this.url = url;
    FakeSocket.instances.push(this);
  }

  get path() {
    if (this.sent.length === 0) this.#opening?.();
    const first = this.sent[0];
    if (!(first instanceof Uint8Array))
      throw new Error("missing media opening");
    return mediaTarget(first);
  }

  send(data: unknown) {
    this.sent.push(data);
  }

  close() {
    this.closed = true;
  }

  answer(value: unknown) {
    act(() => {
      this.onmessage?.(
        new MessageEvent("message", { data: JSON.stringify(value) }),
      );
    });
  }
}

const ada: Bot = { id: 1, name: "Ada", sessionId: 1n };
const ben: Bot = { id: 2, name: "Ben", sessionId: 2n };
const cloud: NodeInfo = {
  id: 9,
  name: "Cloud",
  scopes: BROWSER,
  effective: BROWSER,
  online: true,
};
const studio: NodeInfo = {
  id: 4,
  name: "Studio",
  scopes: SCREEN,
  online: true,
};

let logs = 0;

function makeEngine(): Engine {
  logs += 1;
  return {
    log: logs,
    status: "online",
    error: null,
    deviceId: 1n,
    key: "not-a-real-key",
    bots: [ada, ben],
    nodes: [cloud, studio],
    defaultBrowser: true,
    devices: [],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}

/** Shows the chat the address names, as the workspace does. */
function Page({
  engine,
  members,
  sliding,
}: {
  readonly engine: Engine;
  readonly members: readonly number[];
  /** Chat 1 is still there under the list. */
  readonly sliding: boolean;
}) {
  const views = useLeftViews(engine);
  const chat = useRouteParam("chat");
  const bot =
    chat === "2"
      ? ben
      : chat === "1" || (chat === "list" && sliding)
        ? ada
        : null;
  return (
    <>
      <Input aria-label="Message" />
      {bot === null ? null : (
        <ScreenPanel
          key={bot.id}
          engine={engine}
          sessionId={bot.sessionId}
          bot={bot}
          members={bot === ada ? members : []}
          views={views}
        />
      )}
    </>
  );
}

const button = (name: string) => screen.getByRole("button", { name });
/** Presses `name`, also one in the menu behind the status. */
const press = (name: string) => {
  if (screen.queryByRole("button", { name }) === null) {
    fireEvent.click(screen.getByRole("button", { name: /^Screen options/ }));
  }
  fireEvent.click(button(name));
};
const path = () => window.location.pathname;
const small = () => screen.queryByRole("group", { name: "Screen preview" });
const large = () => screen.queryByRole("dialog", { name: "Screen preview" });
const pinned = () => button("Screen").getAttribute("aria-pressed") === "true";
/** The connections open now, by path. */
const streams = () =>
  FakeSocket.instances
    .filter(({ closed }) => !closed)
    .map((socket) => socket.path);
const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

/** Has the engine accept the newest view. */
function accept(): FakeSocket {
  const socket = FakeSocket.instances.at(-1);
  if (socket === undefined) throw new Error("no socket");
  const ready = new ArrayBuffer(5);
  new Uint8Array(ready).set(new TextEncoder().encode("ready"));
  act(() => {
    socket.onopen?.();
    socket.onmessage?.(new MessageEvent("message", { data: ready }));
  });
  return socket;
}

/** Watches on `socket` for `ms`, while the engine says that it is there. */
async function watch(socket: FakeSocket, ms: number) {
  for (let left = ms; left > 0; left -= 10_000) {
    await wait(Math.min(left, 10_000));
    socket.answer({ type: "alive" });
  }
}

/** Opens a chat page, as a press in the chat list or on a link does. */
const go = (page: string) => {
  act(() => {
    navigate("chat", page);
  });
};

/** Presses Back or Forward; the browser answers later with `popstate`. */
const travel = (delta: number) =>
  act(async () => {
    const arrived = new Promise((resolve) => {
      window.addEventListener("popstate", resolve, { once: true });
    });
    window.history.go(delta);
    await arrived;
  });

/** Opens the page of chat 1, or `link`, with an engine to change. */
function start({
  link = "/chats/1",
  members = [],
}: { link?: string; members?: readonly number[] } = {}) {
  window.history.replaceState(null, "", link);
  let engine = makeEngine();
  let cursor = 0n;
  let sliding = false;
  const page = (among: readonly number[]) => (
    <Page engine={engine} members={among} sliding={sliding} />
  );
  const { rerender } = render(page(members));
  const change = (next: Partial<Engine>, among = members) => {
    engine = { ...engine, ...next };
    rerender(page(among));
  };
  const event = (
    kind: string,
    { text = "", bot = ada }: { text?: string; bot?: Bot } = {},
  ): ChatEvent => {
    cursor += 1n;
    return create(EventSchema, {
      cursor,
      kind,
      text,
      botId: BigInt(bot.id),
      sessionId: 1n,
      createdAtMs: BigInt(Date.now() - SKEW),
    });
  };
  const receive = (...events: readonly ChatEvent[]) => {
    change({ events: [...engine.events, ...events] });
  };
  return {
    change,
    slide: (next: boolean) => {
      sliding = next;
      change({});
    },
    event,
    receive,
    /** Starts a turn of `bot` in chat 1 and returns how it acts and ends. */
    work: (bot = ada) => {
      receive(event("ai_started", { bot }));
      const turn = String(cursor);
      return {
        uses: (target: string) => {
          receive(event("ai_screen", { bot, text: `${turn}:${target}` }));
        },
        ends: () => {
          receive(event("assistant", { bot }));
        },
      };
    },
  };
}

/** Opens Ada's default browser by hand, which pins it. */
function preview(): FakeSocket {
  press("Screen");
  press("Browser");
  press("Open");
  return accept();
}

beforeEach(() => {
  FakeSocket.instances = [];
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
});

afterEach(() => {
  vi.useRealTimers();
});

describe("back in a chat left with a live browser", () => {
  it("opens the small view again as it was, view-only, and leaves the focus", () => {
    start();
    const first = preview();
    act(() => {
      void applyLocal({ op: "screen_view", corner: "bottom-left", width: 400 });
    });
    const width = () =>
      small()?.style.getPropertyValue("--screen-preview-width");
    expect(width()).toBe("400px");

    go("2");
    expect(first.closed).toBe(true);
    expect(streams()).toEqual([]);
    expect(small()).toBeNull();

    const field = screen.getByRole("textbox", { name: "Message" });
    field.focus();
    const { length } = window.history;
    go("1");
    // At once, without a stop at "Preview".
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(screen.queryByRole("button", { name: "Open" })).toBeNull();
    expect(pinned()).toBe(true);
    expect(small()).toHaveAttribute("data-corner", "bottom-left");
    expect(width()).toBe("400px");
    expect(field).toHaveFocus();
    // Only the press on the chat is in the history.
    expect(window.history).toHaveLength(length + 1);
    expect(path()).toBe("/chats/1");
  });

  it("opens the large view again without the control the user had", () => {
    start();
    const first = preview();
    press("Expand screen");
    press("Take control");
    first.answer({ type: "ok" });
    expect(button("Return control to Ada")).toBeInTheDocument();

    go("list");
    go("1");
    const second = accept();
    expect(large()).toBeInTheDocument();
    expect(pinned()).toBe(true);
    expect(button("Take control")).toBeInTheDocument();
    expect(second.sent).not.toContain('{"type":"take"}');
  });

  it("keeps the view of each chat apart", () => {
    start();
    preview();
    press("Expand screen");
    go("2");
    expect(streams()).toEqual([]);
    press("Screen");
    press("Browser");
    press("Cloud");
    press("Open");
    accept();
    expect(streams()).toEqual(["/api/nodes/9/browser/2"]);

    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(large()).toBeInTheDocument();
    go("2");
    expect(streams()).toEqual(["/api/nodes/9/browser/2"]);
    expect(small()).toBeInTheDocument();
  });

  it("waits out the slide of a phone, which shows the chat a little longer", () => {
    const { slide } = start();
    preview();
    press("Expand screen");
    slide(true);
    go("list");
    expect(streams()).toEqual([]);
    expect(large()).toBeNull();
    // Back before it ended.
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(large()).toBeInTheDocument();

    go("list");
    slide(false);
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(large()).toBeInTheDocument();
  });

  it.each(["Close screen", "Stop preview"])("stays closed after %s", (name) => {
    start();
    preview();
    press(name);
    go("2");
    go("1");
    expect(streams()).toEqual([]);
    expect(small()).toBeNull();
    expect(pinned()).toBe(false);
  });

  it("does not bring back a computer", () => {
    const { work } = start();
    work().uses("4");
    expect(small()).toBeInTheDocument();
    go("2");
    go("1");
    expect(small()).toBeNull();
  });

  it("forgets the view when the app's window is closed meanwhile", () => {
    start();
    preview();
    go("list");
    fireEvent(window, new Event("croffle-hide"));
    fireEvent(window, new Event("croffle-show"));
    go("1");
    expect(streams()).toEqual([]);
  });
});

describe("a browser nobody used meanwhile", () => {
  it.each(["small", "large"])(
    "stays closed after its %s view ended",
    (size) => {
      start();
      const socket = preview();
      if (size === "large") {
        press("Expand screen");
      }
      socket.answer({ type: "error", code: "idle" });
      go("2");
      go("1");
      expect(streams()).toEqual([]);
      expect(small() ?? large()).toBeNull();
    },
  );

  it("connects the large view again that ended, once the bot goes on", () => {
    const { work } = start();
    const socket = preview();
    press("Expand screen");
    socket.answer({ type: "error", code: "idle" });
    const turn = work();
    go("2");
    turn.uses("browser");
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(large()).toBeInTheDocument();
  });

  it("comes back only within 10 minutes of its last use", async () => {
    start();
    await watch(preview(), 4 * MINUTE);
    go("2");
    await wait(INACTIVE - 4 * MINUTE - 1000);
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);

    // Never accepted, that view was no use.
    go("2");
    await wait(1000);
    go("1");
    expect(streams()).toEqual([]);
  });

  it("counts what the user did under control as use", async () => {
    start();
    const socket = preview();
    press("Expand screen");
    await watch(socket, 6 * MINUTE);
    press("Take control");
    socket.answer({ type: "ok" });
    go("2");
    await wait(INACTIVE - 1000);
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);
  });

  it("is kept by the bot's actions there, not by those elsewhere", async () => {
    const { work } = start();
    preview();
    const turn = work();
    go("list");
    await wait(8 * MINUTE);
    turn.uses("browser");
    await wait(8 * MINUTE);
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);

    go("list");
    await wait(MINUTE);
    turn.uses("9:browser");
    await wait(MINUTE);
    go("1");
    expect(streams()).toEqual([]);
  });

  it("takes the time of an action from the engine when it was away", async () => {
    const { change, receive, event, work } = start();
    preview();
    const turn = work();
    go("list");
    change({ status: "offline" });
    await wait(8 * MINUTE);
    const missed = event("ai_screen", { text: "1:browser" });
    await wait(8 * MINUTE);
    receive(missed);
    change({ status: "online" });
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);

    go("list");
    await wait(3 * MINUTE);
    turn.ends();
    go("1");
    expect(streams()).toEqual([]);
  });
});

describe("an unpinned view", () => {
  it("comes back while its turn goes on, unpinned", async () => {
    const { work } = start();
    work().uses("browser");
    accept();
    go("2");
    await wait(2 * LINGER);
    go("1");
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(pinned()).toBe(false);
  });

  it.each(["before", "after"])(
    "keeps only the time left when its turn ended %s the user left",
    async (when) => {
      const { work } = start();
      const turn = work();
      turn.uses("browser");
      accept();
      if (when === "before") {
        turn.ends();
        go("2");
      } else {
        go("2");
        turn.ends();
      }
      await wait(LINGER - 10_000);
      go("1");
      expect(small()).toBeInTheDocument();
      // Leaving once more does not start the time over either.
      go("2");
      await wait(5000);
      go("1");
      expect(small()).toBeInTheDocument();
      await wait(4999);
      expect(small()).toBeInTheDocument();
      await wait(1);
      expect(small()).toBeNull();
      expect(streams()).toEqual([]);
    },
  );

  it("stays closed once its time ran out", async () => {
    const { work } = start();
    const turn = work();
    turn.uses("browser");
    accept();
    go("2");
    turn.ends();
    await wait(LINGER);
    go("1");
    expect(small()).toBeNull();
    expect(streams()).toEqual([]);
  });

  it("has followed the bot, which a pinned one has not", () => {
    const { work } = start();
    const turn = work();
    turn.uses("browser");
    accept();
    go("2");
    turn.uses("9:browser");
    go("1");
    expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
    accept();

    press("Pin screen");
    go("2");
    turn.uses("browser");
    go("1");
    expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
  });

  it("starts its time anew when it is unpinned after the way back", async () => {
    const { work } = start();
    const turn = work();
    turn.uses("browser");
    accept();
    turn.ends();
    go("2");
    await wait(LINGER - 1000);
    go("1");
    press("Pin screen");
    await wait(LINGER);
    press("Pin screen");
    await wait(LINGER - 1);
    expect(small()).toBeInTheDocument();
    await wait(1);
    expect(small()).toBeNull();
  });
});

describe("a browser that is not offered any more", () => {
  it.each<{ gone: string; change: Partial<Engine> }>([
    { gone: "the node", change: { nodes: [studio] } },
    {
      gone: "the node's connection",
      change: { nodes: [{ ...cloud, online: false }] },
    },
    { gone: "the grant", change: { nodes: [{ ...cloud, effective: 1 }] } },
    {
      gone: "access of the bot",
      change: { nodes: [{ ...cloud, bot_ids: [2] }] },
    },
  ])("stays closed without $gone", ({ change }) => {
    const page = start({ link: "/chats/1/browser/9" });
    accept();
    go("list");
    page.change(change);
    go("1");
    expect(small()).toBeNull();
    // Nor does it come later.
    page.change({ nodes: [cloud, studio] });
    expect(streams()).toEqual([]);
  });

  it("stays closed without the browser service", () => {
    const { change } = start();
    preview();
    go("list");
    change({ defaultBrowser: false });
    go("1");
    expect(small()).toBeNull();
  });

  it("stays closed when its bot left the chat", () => {
    const { change } = start({
      link: "/chats/1/browser/default/bots/2",
      members: [1, 2],
    });
    accept();
    expect(streams()).toEqual(["/api/browser/2"]);
    go("list");
    change({}, [1]);
    go("1");
    expect(small()).toBeNull();
    expect(streams()).toEqual([]);
  });

  it("is waited for only while the engine is away, without another view", () => {
    const { change } = start();
    preview();
    go("list");
    change({ status: "offline" });
    go("1");
    expect(small()).toBeNull();
    go("2");
    go("1");
    change({ status: "online" });
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(pinned()).toBe(true);
  });
});

describe("the address on the way back", () => {
  it("goes first when it names another view", () => {
    start();
    preview();
    press("Expand screen");
    go("2");
    go("1/browser/9");
    expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
    expect(small()).toBeInTheDocument();
    expect(path()).toBe("/chats/1/browser/9");
  });

  it.each([
    {
      what: "a message",
      open: () => {
        navigate("chat", "1/messages/5");
      },
      at: "/chats/1/messages/5",
    },
    {
      what: "a question from Inbox",
      open: () => {
        navigate("chat", "1", "push", {
          item: {
            mount: "this one",
            kind: "question",
            target: "7",
            page: "1",
          },
          stays: true,
        });
      },
      at: "/chats/1",
    },
  ])("shows $what beside a view that was large", ({ open, at }) => {
    start();
    preview();
    press("Expand screen");
    go("2");
    act(open);
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(large()).toBeNull();
    expect(small()).toBeInTheDocument();
    expect(path()).toBe(at);
  });

  it("opens the view again on Back, and closes it on Back within the chat", async () => {
    start();
    preview();
    press("Expand screen");
    go("2");
    const { length } = window.history;
    await travel(-1);
    expect(path()).toBe("/chats/1/browser/default");
    expect(large()).toBeInTheDocument();
    expect(streams()).toEqual(["/api/browser/1"]);

    await travel(-1);
    expect(path()).toBe("/chats/1");
    expect(large()).toBeNull();
    expect(streams()).toEqual([]);

    await travel(2);
    expect(path()).toBe("/chats/2");
    go("1");
    expect(streams()).toEqual([]);
    expect(window.history).toHaveLength(length + 1);
  });

  it("opens a closed browser for a link, not for Back", async () => {
    start();
    preview();
    go("2");
    await wait(INACTIVE);
    const { length } = window.history;
    await travel(-1);
    expect(streams()).toEqual([]);
    expect(small()).toBeNull();
    expect(path()).toBe("/chats/1");
    expect(window.history).toHaveLength(length);
    await travel(1);
    expect(path()).toBe("/chats/2");

    go("1/browser/default");
    expect(streams()).toEqual(["/api/browser/1"]);
  });
});
