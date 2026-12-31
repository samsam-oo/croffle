import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  EnvelopeSchema,
  ErrorSchema,
  EventSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { RpcMediaOpenSchema } from "../../generated/croffle/v1/rpc_pb";
import { mediaTarget } from "../../test/socket";
import { Button } from "../../ui";
import { applyLocal } from "../chat/manageLocal";
import type { Bot, ChatEvent, Engine, NodeInfo } from "../connection";
import { navigate } from "../shell/navigation";
import { offerDock } from "./dock";
import { openScreen, type ScreenPhase } from "./screen";
import { raiseScreen } from "./raise";
import { ScreenPanel } from "./ScreenPanel";

/** Not a real key; only used to prove it stays out of URLs. */
const KEY = "0123456789abcdef".repeat(4);

const bytes = (text: string) => new TextEncoder().encode(text);

/** A WebSocket the test drives by hand. */
class FakeSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static instances: FakeSocket[] = [];
  /** Every opening and closing, retaining the actual typed opening target. */
  static events: { readonly socket: FakeSocket; readonly kind: "+" | "-" }[] =
    [];
  static get history(): string[] {
    return FakeSocket.events.map(({ socket, kind }) => `${kind}${socket.path}`);
  }

  readyState = FakeSocket.CONNECTING;
  binaryType = "blob";
  protocol = "";
  #onopen: ((event: Event) => void) | null = null;
  #opening: ((event: Event) => void) | null = null;
  get onopen() {
    return this.#onopen;
  }
  set onopen(value: ((event: Event) => void) | null) {
    this.#onopen = value;
    if (value !== null) this.#opening = value;
  }
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  readonly sent: (string | Uint8Array)[] = [];
  closed = false;

  readonly url: string;
  readonly protocols: string | string[] | undefined;

  constructor(url: string, protocols?: string | string[]) {
    this.url = url;
    this.protocols = protocols;
    FakeSocket.instances.push(this);
    FakeSocket.events.push({ socket: this, kind: "+" });
  }

  get path() {
    if (this.sent.length === 0) this.#opening?.(new Event("open"));
    const first = this.sent[0];
    if (!(first instanceof Uint8Array))
      throw new Error("missing media opening");
    return mediaTarget(first);
  }

  send(data: string | Uint8Array) {
    this.sent.push(data);
  }

  close() {
    if (!this.closed) {
      FakeSocket.events.push({ socket: this, kind: "-" });
    }
    this.closed = true;
    this.readyState = FakeSocket.CLOSED;
  }

  open() {
    this.readyState = FakeSocket.OPEN;
    this.protocol = "croffle.media.v1";
    this.onopen?.(new Event("open"));
  }

  /** Delivers `data` in an ArrayBuffer of this realm, as a browser does. */
  receive(data: Uint8Array) {
    const buffer = new ArrayBuffer(data.byteLength);
    new Uint8Array(buffer).set(data);
    this.onmessage?.(new MessageEvent("message", { data: buffer }));
  }

  /** Delivers a JSON answer, as the browser's socket does. */
  answer(value: unknown) {
    this.onmessage?.(
      new MessageEvent("message", { data: JSON.stringify(value) }),
    );
  }

  serverClose() {
    this.readyState = FakeSocket.CLOSED;
    this.onclose?.(new CloseEvent("close", { code: 1000 }));
  }
}

/** Stands in for noVNC's RFB: takes over the open socket in its constructor. */
const novnc = vi.hoisted(() => {
  class FakeRfb extends EventTarget {
    static instances: FakeRfb[] = [];
    viewOnly = false;
    scaleViewport = false;
    focused = 0;
    disconnected = false;
    readonly received: Uint8Array[] = [];
    readonly credentials: unknown[] = [];
    readonly keys: [number, string | null, boolean | undefined][] = [];
    readonly target: Element;
    readonly channel: WebSocket;
    readonly options: unknown;

    constructor(target: Element, channel: WebSocket, options: unknown) {
      super();
      this.target = target;
      this.channel = channel;
      this.options = options;
      FakeRfb.instances.push(this);
      channel.onmessage = (event: MessageEvent<ArrayBuffer>) => {
        this.received.push(new Uint8Array(event.data));
      };
      target.append(document.createElement("canvas"));
    }

    emit(type: string, detail: unknown) {
      this.dispatchEvent(new CustomEvent(type, { detail }));
    }

    disconnect() {
      this.disconnected = true;
      this.channel.close();
    }

    sendCredentials(credentials: unknown) {
      this.credentials.push(credentials);
    }

    /** Like noVNC, drops keys while view-only. */
    sendKey(keysym: number, code: string | null, down?: boolean) {
      if (!this.viewOnly) {
        this.keys.push([keysym, code, down]);
      }
    }

    focus() {
      this.focused += 1;
    }
  }
  return { FakeRfb };
});

vi.mock("@novnc/novnc", () => ({ default: novnc.FakeRfb }));

const ada: Bot = { id: 1, name: "Ada", sessionId: 1n };
const ben: Bot = { id: 2, name: "Ben", sessionId: 20n };
const cleo: Bot = { id: 3, name: "Cleo", sessionId: 30n };

let logs = 0;

/** An engine with a log of its own, as closed screens are kept per log. */
function fakeEngine(overrides: Partial<Engine> = {}): Engine {
  logs += 1;
  return {
    log: logs,
    status: "online",
    error: null,
    deviceId: 1n,
    key: KEY,
    bots: [ada, ben, cleo],
    nodes: [],
    defaultBrowser: false,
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
    ...overrides,
  };
}

const screenNode: NodeInfo = {
  id: 4,
  scopes: 7,
  online: true,
  name: "Studio",
};
const otherNode: NodeInfo = {
  id: 6,
  scopes: 4,
  online: true,
  name: "Laptop",
};

/** The chat the panel floats over. */
const CHAT = 1n;

/** The panel over a chat Ada leads; a group chat names its `members`. */
function panel(
  engine: Engine,
  sessionId = CHAT,
  members: readonly number[] = [],
) {
  return (
    <ScreenPanel
      engine={engine}
      sessionId={sessionId}
      bot={ada}
      members={members}
    />
  );
}

/** Opens the page of the chat `sessionId`, as a press on its row does. */
const openChat = (sessionId: bigint) => {
  act(() => {
    navigate("chat", String(sessionId));
  });
};

function lastSocket(): FakeSocket {
  const socket = FakeSocket.instances.at(-1);
  if (socket === undefined) throw new Error("no socket");
  return socket;
}

function lastRfb() {
  const rfb = novnc.FakeRfb.instances.at(-1);
  if (rfb === undefined) throw new Error("no viewer");
  return rfb;
}

const button = (name: string) => screen.getByRole("button", { name });
/** The status of the window, which opens the menu behind it. */
const options = () => screen.getByRole("button", { name: /^Screen options/ });
const menu = () => screen.queryByRole("group", { name: "Screen options" });
/** As `button`, also for one in that menu, which it opens then. */
const choice = (name: string) => {
  if (screen.queryByRole("button", { name }) === null) {
    fireEvent.click(options());
  }
  return button(name);
};
/** The window on standby. */
const popup = () => screen.queryByRole("group", { name: "Screen" });
/** What the header's button says of the screen. */
const trigger = () => ({
  pinned: button("Screen").getAttribute("aria-pressed") === "true",
  open: button("Screen").getAttribute("aria-expanded") === "true",
});
const CLOSED = { pinned: false, open: false };
/** The name of the screen shown, or null while none is. */
const viewed = () =>
  screen
    .queryByRole("region", { name: /^Screen of/ })
    ?.getAttribute("aria-label") ?? null;

/**
 * What the viewer calls itself, such as "Studio", "Ada · Cloud", or "Ada ·
 * Default browser"; null while closed or on standby.
 */
const subject = () =>
  screen.queryByLabelText("Screen preview")?.querySelector(".sr-only")
    ?.textContent ?? null;
/** What the group `name` offers, as `[name, pressed]`. */
const choicesOf = (name: string) =>
  within(screen.getByRole("group", { name }))
    .getAllByRole("button")
    .map((choice) => [
      choice.textContent,
      choice.getAttribute("aria-pressed") === "true",
    ]);
/** The source that is shown or offered, of the two to switch between. */
const source = () => {
  const shown = choice("Computer").getAttribute("aria-pressed") === "true";
  if (menu() !== null) {
    fireEvent.click(options());
  }
  return shown ? "Computer" : "Browser";
};
/** The connections open now, by path. */
const streams = () =>
  FakeSocket.instances
    .filter((socket) => !socket.closed)
    .map((socket) => socket.path);
/** Waits until `path` is the only connection; noVNC loads before its own. */
const streaming = (path: string) =>
  act(() =>
    vi.waitFor(() => {
      expect(streams()).toEqual([path]);
    }),
  );

/** Opens the idle popup, previews, and lets the engine accept it. */
async function startPreview(user: UserEvent) {
  const before = FakeSocket.instances.length;
  await user.click(button("Screen"));
  await user.click(button("Open"));
  await waitFor(() => {
    expect(FakeSocket.instances).toHaveLength(before + 1);
  });
  const socket = lastSocket();
  act(() => {
    socket.open();
    socket.receive(bytes("ready"));
  });
  return { socket, rfb: lastRfb() };
}

/** Previews the computer and waits until it is live. */
async function goLive(user: UserEvent) {
  const started = await startPreview(user);
  act(() => {
    started.rfb.emit("connect", {});
  });
  return started;
}

/** What takes, cancels, or returns control: only ever in the large view. */
const controls = () =>
  screen.queryAllByRole("button", { name: /take ?over|control|keyboard/i });

/** Neither noVNC nor its picture takes any input. */
const sealed = (rfb: {
  readonly viewOnly: boolean;
  readonly target: Element;
}) => rfb.viewOnly && rfb.target.closest("[inert]") !== null;

/**
 * Previews a desktop called `desktop`, takes over, and hands back twice:
 * with Shift+Esc (Shift still held) and with the button. Returns the keys
 * the viewer let through.
 */
async function handBackFrom(desktop: string) {
  const user = userEvent.setup();
  render(panel(fakeEngine({ nodes: [screenNode] })));
  const { rfb } = await startPreview(user);
  act(() => {
    rfb.emit("desktopname", { name: desktop });
    rfb.emit("connect", {});
  });
  await user.click(button("Expand screen"));

  await user.click(button("Take over"));
  expect(rfb.keys).toEqual([]);
  const canvas = rfb.target.querySelector("canvas");
  if (canvas === null) throw new Error("no canvas");
  fireEvent.keyDown(canvas, { key: "Escape", shiftKey: true });
  expect(rfb.viewOnly).toBe(true);

  await user.click(button("Take over"));
  await user.click(button("Exit takeover"));
  expect(rfb.viewOnly).toBe(true);
  return rfb.keys;
}

beforeEach(() => {
  FakeSocket.instances = [];
  FakeSocket.events = [];
  novnc.FakeRfb.instances = [];
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
});

describe("idle popup", () => {
  it("opens pinned from the Screen button and closes on Escape, a second press, or its X, not on a press outside", async () => {
    const user = userEvent.setup();
    render(
      <>
        <p>Outside</p>
        {panel(fakeEngine({ nodes: [screenNode] }))}
      </>,
    );
    const opener = button("Screen");
    expect(trigger()).toEqual(CLOSED);
    expect(popup()).not.toBeInTheDocument();

    await user.click(opener);
    expect(trigger()).toEqual({ pinned: true, open: true });
    expect(popup()).toBeInTheDocument();
    expect(button("Open")).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(popup()).not.toBeInTheDocument();
    expect(trigger()).toEqual(CLOSED);
    expect(opener).toHaveFocus();

    await user.click(opener);
    await user.click(opener);
    expect(popup()).not.toBeInTheDocument();
    expect(trigger()).toEqual(CLOSED);

    await user.click(opener);
    await user.click(button("Close screen"));
    expect(popup()).not.toBeInTheDocument();
    expect(trigger()).toEqual(CLOSED);
    expect(opener).toHaveFocus();

    await user.click(opener);
    await user.click(screen.getByText("Outside"));
    fireEvent.blur(window);
    expect(popup()).toBeInTheDocument();
    expect(trigger()).toEqual({ pinned: true, open: true });
    expect(FakeSocket.instances).toHaveLength(0);
  });

  it("toggles on every press, also from inside the popup and from the keyboard", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const opener = button("Screen");
    const presses = [
      () => user.click(opener),
      () => user.pointer({ keys: "[TouchA]", target: opener }),
      () => user.keyboard("{Enter}"),
      () => user.keyboard(" "),
    ];
    for (const press of presses) {
      opener.focus();
      await press();
      expect(popup()).toBeInTheDocument();
      expect(trigger()).toEqual({ pinned: true, open: true });
      // Opening moved the focus to Preview.
      act(() => {
        opener.focus();
      });
      await press();
      expect(popup()).not.toBeInTheDocument();
      expect(trigger()).toEqual(CLOSED);
    }

    // The press takes the focus out of the popup before it clicks: closing
    // on that alone would let the click open it again.
    await user.click(opener);
    expect(button("Open")).toHaveFocus();
    await user.click(opener);
    expect(popup()).not.toBeInTheDocument();
    expect(FakeSocket.instances).toHaveLength(0);
  });

  it("does not report missing nodes before the engine connects", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ status: "connecting", nodes: [] })));
    await user.click(button("Screen"));
    expect(popup()).toHaveTextContent("Connecting to the engine.");
    expect(screen.queryByText("No nodes yet")).not.toBeInTheDocument();
  });

  it("points to Settings without nodes and manages none itself", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine()));
    await user.click(button("Screen"));
    expect(popup()).toHaveTextContent("No nodes yet");
    expect(popup()).toHaveTextContent("Add one in Settings");
    expect(
      screen.queryByRole("button", { name: "Add node" }),
    ).not.toBeInTheDocument();
  });

  it("offers no preview while the engine is offline", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ status: "offline", nodes: [screenNode] })));
    await user.click(button("Screen"));
    expect(popup()).toHaveTextContent("No screen while the engine is offline.");
    expect(
      screen.queryByRole("button", { name: "Open" }),
    ).not.toBeInTheDocument();
  });

  it("offers a preview only for online nodes with the screen scope", async () => {
    const user = userEvent.setup();
    render(
      panel(
        fakeEngine({
          nodes: [
            { id: 1, scopes: 3, online: true },
            { id: 2, scopes: 4, online: false },
          ],
        }),
      ),
    );
    await user.click(button("Screen"));
    expect(
      screen.queryByRole("button", { name: "Open" }),
    ).not.toBeInTheDocument();
    expect(popup()).toHaveTextContent(
      "No node allowed to use Screen is online",
    );
  });

  it("tells nodes of the same name apart as Settings does, never by ID", async () => {
    const user = userEvent.setup();
    render(
      panel(
        fakeEngine({
          nodes: [
            // Not offered, yet it keeps its number.
            { id: 2, scopes: 3, online: true, name: "Studio" },
            screenNode,
            { id: 6, scopes: 4, online: true, hostname: "Studio" },
            { id: 8, scopes: 4, online: true },
          ],
        }),
      ),
    );
    await user.click(button("Screen"));
    await user.click(options());
    const choices = screen.getByRole("group", { name: "Node to view" });
    expect(
      within(choices)
        .getAllByRole("button")
        .map((choice) => [
          choice.textContent,
          choice.getAttribute("aria-pressed"),
        ]),
    ).toEqual([
      ["Studio (2)", "true"],
      ["Studio (3)", "false"],
      ["Unnamed node", "false"],
    ]);
    await user.click(button("Studio (3)"));
    expect(popup()).toHaveTextContent("The screen of Studio (3) can be viewed");
    await user.click(button("Open"));
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1);
    });
    expect(lastSocket().url).toBe("ws://localhost:3000/rpc/media");
    expect(lastSocket().path).toBe("/api/nodes/6/screen");
    expect(viewed()).toBe("Screen of Studio (3)");
  });
});

describe("screen viewer", () => {
  it("authenticates, then hands the open socket to noVNC without losing bytes", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    await user.click(button("Screen"));
    await user.click(button("Open"));
    expect(popup()).not.toBeInTheDocument();
    expect(button("Move screen preview")).toHaveFocus();
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1);
    });
    const socket = lastSocket();
    expect(socket.url).toBe("ws://localhost:3000/rpc/media");
    expect(socket.url).not.toContain(KEY);
    expect(socket.protocols).toBe("croffle.media.v1");
    expect(socket.binaryType).toBe("arraybuffer");

    act(() => {
      socket.open();
    });
    expect(socket.sent).toHaveLength(1);
    const [first] = socket.sent;
    if (!(first instanceof Uint8Array)) throw new Error("no frame");
    const opening = fromBinary(RpcMediaOpenSchema, first);
    expect(opening.key).toBe(KEY);
    expect(opening.stream).toEqual({ case: "screen", value: 4n });

    act(() => {
      socket.receive(bytes("ready"));
      socket.receive(bytes("RFB 003.008\n"));
    });
    const rfb = lastRfb();
    expect(rfb.channel).toBe(socket);
    expect(
      rfb.received.map((chunk) => new TextDecoder().decode(chunk)),
    ).toEqual(["RFB 003.008\n"]);
    expect(
      screen.getByRole("region", { name: "Screen of Studio" }),
    ).toContainElement(rfb.target as HTMLElement);
    expect(rfb.viewOnly).toBe(true);
    expect(rfb.scaleViewport).toBe(true);
    expect(screen.getByRole("status")).toHaveTextContent("Starting screen");

    act(() => {
      rfb.emit("connect", {});
    });
    expect(screen.getByRole("status")).toHaveTextContent("View only");
  });

  it("gives control only in takeover and hands it back in the large viewer", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await startPreview(user);
    await user.click(button("Expand screen"));
    expect(button("Take over")).toBeDisabled();
    act(() => {
      rfb.emit("connect", {});
    });
    expect(sealed(rfb)).toBe(true);
    expect(rfb.focused).toBe(0);

    await user.click(button("Take over"));
    expect(sealed(rfb)).toBe(false);
    expect(rfb.viewOnly).toBe(false);
    expect(rfb.focused).toBe(1);
    const canvas = rfb.target.querySelector("canvas");
    if (canvas === null) throw new Error("no canvas");
    // Escape alone is for the screen, and leaves the view as it is.
    fireEvent.keyDown(canvas, { key: "Escape" });
    expect(rfb.viewOnly).toBe(false);
    fireEvent.keyDown(canvas, { key: "Escape", shiftKey: true });
    expect(sealed(rfb)).toBe(true);
    expect(button("Take over")).toHaveFocus();

    await user.click(button("Take over"));
    await user.click(button("Exit takeover"));
    expect(sealed(rfb)).toBe(true);
    expect(button("Take over")).toHaveFocus();
    expect(
      screen.getByRole("dialog", { name: "Screen preview" }),
    ).toBeInTheDocument();
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("offers no control in the small viewer, and none by itself once large", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await startPreview(user);
    expect(controls()).toEqual([]);
    act(() => {
      rfb.emit("connect", {});
    });
    expect(controls()).toEqual([]);
    expect(sealed(rfb)).toBe(true);

    await user.click(button("Expand screen"));
    expect(button("Take over")).toBeEnabled();
    expect(sealed(rfb)).toBe(true);
    expect(rfb.focused).toBe(0);
  });

  it("takes control away when minimized, on the same stream", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await goLive(user);
    await user.click(button("Expand screen"));
    await user.click(button("Take over"));
    expect(screen.getByRole("status")).toHaveTextContent("You are in control");
    await user.click(button("Minimize screen"));
    expect(sealed(rfb)).toBe(true);
    expect(rfb.disconnected).toBe(false);
    expect(controls()).toEqual([]);
    expect(screen.getByRole("status")).toHaveTextContent("View only");

    await user.click(button("Expand screen"));
    expect(sealed(rfb)).toBe(true);
    expect(button("Take over")).toBeEnabled();
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("ends control with the stream and starts the next one without it", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await goLive(user);
    await user.click(button("Expand screen"));
    await user.click(button("Take over"));
    act(() => {
      rfb.emit("disconnect", { clean: false });
    });
    expect(screen.getByRole("alert")).toHaveTextContent("broke off");
    expect(
      screen.queryByRole("button", { name: /take ?over/i }),
    ).not.toBeInTheDocument();

    await user.click(button("Reconnect"));
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(2);
    });
    accept();
    const next = lastRfb();
    expect(next).not.toBe(rfb);
    act(() => {
      next.emit("connect", {});
    });
    expect(sealed(next)).toBe(true);
    expect(next.focused).toBe(0);
    expect(button("Take over")).toBeEnabled();
  });

  it("lets go of held keys on the built-in macOS screen when handing back", async () => {
    const release = [0x00ff_ffff, "Unidentified", false];
    expect(await handBackFrom("croffle macOS")).toEqual([release, release]);
  });

  it("sends no extra key to another VNC server when handing back", async () => {
    expect(await handBackFrom("Office Mac")).toEqual([]);
  });

  it("closes the stream on Close screen and when the screen scope is withdrawn", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(panel(engine));
    const first = await startPreview(user);

    await user.click(button("Close screen"));
    expect(first.rfb.disconnected).toBe(true);
    expect(first.socket.closed).toBe(true);
    expect(viewed()).toBeNull();
    expect(popup()).not.toBeInTheDocument();
    expect(button("Screen")).toHaveFocus();

    const second = await startPreview(user);
    act(() => {
      second.rfb.emit("connect", {});
    });
    await user.click(button("Expand screen"));
    rerender(panel({ ...engine, nodes: [{ ...screenNode, scopes: 3 }] }));
    expect(second.rfb.disconnected).toBe(true);
    expect(popup()).toHaveTextContent(
      "Waiting for Studio to share its screen again.",
    );
    expect(viewed()).toBeNull();

    // It comes back small, never over the whole app.
    rerender(panel(engine));
    expect(viewed()).toBe("Screen of Studio");
    expect(button("Expand screen")).toBeInTheDocument();
  });

  it("closes a waiting preview from its popup", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(panel(engine));
    await startPreview(user);
    rerender(panel({ ...engine, nodes: [] }));
    expect(popup()).toHaveTextContent("Waiting for the node to share");
    await user.click(button("Close screen"));
    expect(popup()).not.toBeInTheDocument();
    expect(button("Screen")).toHaveFocus();
    rerender(panel(engine));
    expect(viewed()).toBeNull();
  });

  it("notes quietly that another device views the screen and reconnects only on request", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(button("Open"));
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1);
    });
    const socket = lastSocket();
    const refusal = toBinary(
      EnvelopeSchema,
      create(EnvelopeSchema, {
        payload: {
          case: "error",
          value: create(ErrorSchema, { code: "conflict" }),
        },
      }),
    );
    act(() => {
      socket.open();
      socket.receive(refusal);
      socket.serverClose();
    });
    expect(
      screen.getByText("Another device is viewing this screen."),
    ).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(socket.closed).toBe(true);
    expect(novnc.FakeRfb.instances).toHaveLength(0);

    rerender(panel(working(engine, 10)));
    rerender(panel(working(engine, 10, uses(11, 10, 4))));
    expect(FakeSocket.instances).toHaveLength(1);

    await user.click(button("Reconnect"));
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(2);
    });
  });

  it("reports a stream that breaks off", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await startPreview(user);
    act(() => {
      rfb.emit("disconnect", { clean: false });
    });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The screen stream broke off.",
    );
    expect(button("Reconnect")).toBeEnabled();
  });

  it("sends a requested VNC login once and keeps no copy", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await startPreview(user);
    act(() => {
      rfb.emit("credentialsrequired", { types: ["password"] });
    });

    await user.type(screen.getByLabelText("VNC password"), "not-a-secret");
    await user.click(button("Unlock screen"));
    expect(rfb.credentials).toEqual([{ password: "not-a-secret" }]);
    expect(screen.queryByLabelText("VNC password")).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Starting screen");

    act(() => {
      rfb.emit("securityfailure", { status: 1 });
      rfb.emit("disconnect", { clean: false });
    });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The VNC server refused the login.",
    );
  });

  it("does not carry a preview, takeover, or node choice to another chat", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode, otherNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(choice("Laptop"));
    expect(popup()).toHaveTextContent("The screen of Laptop can be viewed");
    await user.click(button("Close screen"));
    const { socket, rfb } = await startPreview(user);
    expect(socket.url).toBe("ws://localhost:3000/rpc/media");
    expect(socket.path).toBe("/api/nodes/6/screen");
    act(() => {
      rfb.emit("connect", {});
    });
    await user.click(button("Expand screen"));
    await user.click(button("Take over"));
    expect(rfb.viewOnly).toBe(false);

    openChat(2n);
    rerender(panel(engine, 2n));
    expect(rfb.disconnected).toBe(true);
    expect(socket.closed).toBe(true);
    expect(viewed()).toBeNull();
    await user.click(button("Screen"));
    expect(popup()).toHaveTextContent("The screen of Studio can be viewed");

    openChat(CHAT);
    rerender(panel(engine));
    expect(viewed()).toBeNull();
    expect(popup()).not.toBeInTheDocument();
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("opens a single socket under StrictMode", async () => {
    const user = userEvent.setup();
    render(
      <StrictMode>{panel(fakeEngine({ nodes: [screenNode] }))}</StrictMode>,
    );
    await startPreview(user);
    expect(FakeSocket.instances).toHaveLength(1);
    expect(novnc.FakeRfb.instances).toHaveLength(1);
  });
});

const browserNode: NodeInfo = {
  id: 9,
  scopes: 8,
  effective: 8,
  online: true,
  name: "Cloud",
};
const otherBrowserNode: NodeInfo = { ...browserNode, id: 12, name: "Backup" };
/** One node that shares its screen and has a browser. */
const bothNode: NodeInfo = {
  id: 5,
  scopes: 15,
  effective: 15,
  online: true,
  name: "Den",
};

/** Lets the engine accept the newest connection. */
function accept() {
  const socket = lastSocket();
  act(() => {
    socket.open();
    socket.receive(bytes("ready"));
  });
  return socket;
}

describe("choosing between the computer and the browser", () => {
  it("offers both under one Screen button, the computer first", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode, browserNode] })));
    expect(screen.getAllByRole("button")).toEqual([button("Screen")]);

    await user.click(button("Screen"));
    expect(source()).toBe("Computer");
    expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
    await user.click(choice("Browser"));
    expect(source()).toBe("Browser");
    expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
    // One bot and one node leave nothing else to choose.
    await user.click(options());
    expect(
      within(screen.getByRole("group", { name: "Screen options" }))
        .getAllByRole("group")
        .map((group) => group.getAttribute("aria-label")),
    ).toEqual(["Screen source"]);
    expect(FakeSocket.instances).toHaveLength(0);

    await user.click(button("Open"));
    expect(popup()).not.toBeInTheDocument();
    expect(button("Move screen preview")).toHaveFocus();
    expect(subject()).toBe("Ada · Cloud");
    expect(source()).toBe("Browser");
    expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
  });

  it.each([
    ["only a browser can be shown", [browserNode], "Browser"],
    ["neither can be shown", [], "Computer"],
    [
      "the browser's node is offline",
      [{ ...browserNode, effective: 0, online: false }],
      "Computer",
    ],
  ])("starts from the right one when %s", async (_case, nodes, first) => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes })));
    await user.click(button("Screen"));
    expect(source()).toBe(first);
  });

  it.each([
    ["no node", [], "The browser service is not running."],
    // An engine from before the scope never tells what a node offers.
    ["an older engine", [screenNode], "The browser service is not running."],
    [
      "a node not allowed",
      [{ id: 9, scopes: 7, effective: 7, online: true }],
      "The browser service is not running.",
    ],
    [
      "a node without a browser",
      [{ id: 9, scopes: 15, effective: 7, online: true }],
      "does not offer one",
    ],
    [
      "an offline node",
      [{ ...browserNode, effective: 0, online: false }],
      "No node allowed to use Browser is online",
    ],
  ])(
    "says why there is no browser with %s, and leads back",
    async (_case, nodes, reason) => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes })));
      await user.click(button("Screen"));
      await user.click(choice("Browser"));
      expect(source()).toBe("Browser");
      expect(popup()).toHaveTextContent(reason);
      expect(
        screen.queryByRole("button", { name: "Open" }),
      ).not.toBeInTheDocument();

      await user.click(choice("Computer"));
      expect(source()).toBe("Computer");
      expect(popup()).not.toHaveTextContent(reason);
      expect(FakeSocket.instances).toHaveLength(0);
    },
  );

  it("offers a browser that comes up while its popup waits", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ status: "connecting" });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    expect(popup()).toHaveTextContent("Connecting to the engine.");
    rerender(
      panel({ ...engine, status: "online", nodes: [screenNode, browserNode] }),
    );
    expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
    expect(FakeSocket.instances).toHaveLength(0);
  });

  it("shows the browser of the chosen bot of the chat on the chosen node", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({
      nodes: [screenNode, browserNode, otherBrowserNode],
    });
    render(panel(engine, CHAT, [1, 2]));
    await user.click(button("Screen"));
    expect(
      screen.queryByRole("group", { name: "Bot" }),
    ).not.toBeInTheDocument();
    await user.click(choice("Browser"));
    await user.click(options());
    // Only the chat's own bots, its lead first.
    expect(
      within(screen.getByRole("group", { name: "Bot" }))
        .getAllByRole("button")
        .map((choice) => choice.textContent),
    ).toEqual(["Ada", "Ben"]);
    await user.click(choice("Ben"));
    await user.click(options());
    await user.click(
      within(screen.getByRole("group", { name: "Browser to view" })).getByRole(
        "button",
        { name: "Backup" },
      ),
    );
    // A look at the computer forgets neither.
    await user.click(choice("Computer"));
    await user.click(choice("Browser"));
    expect(popup()).toHaveTextContent("Ben is not using the browseron Backup");
    await user.click(button("Open"));
    expect(subject()).toBe("Ben · Backup");

    // Nor does one while it is live.
    await user.click(choice("Computer"));
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Browser"));
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/12/browser/2",
      "-/api/nodes/12/browser/2",
      "+/api/nodes/4/screen",
      "-/api/nodes/4/screen",
      "+/api/nodes/12/browser/2",
    ]);
  });

  it.each([
    { size: "small", role: "group" },
    { size: "large", role: "dialog" },
  ])(
    "switches in the $size viewer, ending one connection before the next",
    async ({ size, role }) => {
      const user = userEvent.setup();
      render(
        panel(
          fakeEngine({
            defaultBrowser: true,
            nodes: [screenNode, browserNode],
          }),
        ),
      );
      await startPreview(user);
      if (size === "large") {
        await user.click(button("Expand screen"));
      }
      expect(source()).toBe("Computer");

      await user.click(choice("Browser"));
      expect(subject()).toBe("Ada · Default browser");
      expect(source()).toBe("Browser");
      expect(
        screen.getByRole(role, { name: "Screen preview" }),
      ).toBeInTheDocument();
      // Large, its tab gave way to those of the browser.
      expect(
        size === "small"
          ? options()
          : screen.getByRole(role, { name: "Screen preview" }),
      ).toHaveFocus();
      expect(trigger()).toEqual({ pinned: true, open: true });

      await user.click(choice("Computer"));
      await streaming("/api/nodes/4/screen");
      accept();
      expect(subject()).toBe("Studio");
      expect(lastRfb().viewOnly).toBe(true);
      expect(
        screen.getByRole(role, { name: "Screen preview" }),
      ).toBeInTheDocument();
      expect(FakeSocket.history).toEqual([
        "+/api/nodes/4/screen",
        "-/api/nodes/4/screen",
        "+/api/browser/1",
        "-/api/browser/1",
        "+/api/nodes/4/screen",
      ]);
    },
  );

  it("gives up control of the browser when switched away", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode, browserNode] })));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(button("Open"));
    const first = accept();
    await user.click(button("Expand screen"));
    await user.click(button("Take control"));
    expect(first.sent.at(-1)).toBe('{"type":"take"}');
    act(() => {
      first.answer({ type: "ok" });
    });
    expect(button("Return control to Ada")).toBeInTheDocument();

    await user.click(choice("Computer"));
    expect(first.closed).toBe(true);
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Browser"));
    accept();
    expect(button("Take control")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /^Return control/ }),
    ).not.toBeInTheDocument();
  });

  it("explains a source it cannot switch to instead of connecting", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { socket } = await startPreview(user);
    await user.click(choice("Browser"));
    expect(socket.closed).toBe(true);
    expect(subject()).toBeNull();
    expect(source()).toBe("Browser");
    expect(popup()).toHaveTextContent("The browser service is not running.");
    expect(options()).toHaveFocus();

    await user.click(choice("Computer"));
    expect(button("Open")).toBeEnabled();
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("waits for a browser that went away and moves to no other node by itself", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [browserNode, otherBrowserNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(button("Open"));
    const lost: Engine = {
      ...engine,
      nodes: [
        { ...browserNode, effective: 0, online: false },
        otherBrowserNode,
      ],
    };
    rerender(panel(lost));
    expect(popup()).toHaveTextContent(
      "Waiting for Ada's browser on Cloud to come back.",
    );
    expect(streams()).toEqual([]);

    rerender(panel(engine));
    expect(subject()).toBe("Ada · Cloud");
    rerender(panel(lost));
    await user.click(choice("Backup"));
    expect(subject()).toBe("Ada · Backup");
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/9/browser/1",
      "-/api/nodes/9/browser/1",
      "+/api/nodes/9/browser/1",
      "-/api/nodes/9/browser/1",
      "+/api/nodes/12/browser/1",
    ]);
  });

  it("carries neither the browser nor the pin to another chat", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [browserNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(button("Open"));
    expect(trigger()).toEqual({ pinned: true, open: true });

    openChat(2n);
    rerender(panel(engine, 2n));
    expect(streams()).toEqual([]);
    expect(trigger()).toEqual(CLOSED);
    await user.click(button("Screen"));
    expect(trigger()).toEqual({ pinned: true, open: true });

    openChat(CHAT);
    rerender(panel(engine));
    expect(trigger()).toEqual(CLOSED);
    expect(popup()).not.toBeInTheDocument();
    expect(FakeSocket.instances).toHaveLength(1);
  });
});

describe("a node open to only some bots", () => {
  const adaNode: NodeInfo = { ...browserNode, bot_ids: [1] };
  const benNode: NodeInfo = { ...otherBrowserNode, bot_ids: [2] };

  it("offers each bot only the browsers it may use, and names one before it connects", async () => {
    const user = userEvent.setup();
    const nodes = [{ ...screenNode, bot_ids: [] }, adaNode, benNode];
    render(panel(fakeEngine({ nodes }), CHAT, [1, 2]));
    await user.click(button("Screen"));
    // The choice of bots says nothing of the user's own view of a computer.
    expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
    await user.click(choice("Browser"));
    expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
    expect(
      screen.queryByRole("group", { name: "Browser to view" }),
    ).not.toBeInTheDocument();
    await user.click(choice("Ben"));
    expect(popup()).toHaveTextContent("Ben is not using the browseron Backup");
    await user.click(button("Open"));
    expect(streams()).toEqual(["/api/nodes/12/browser/2"]);

    await user.click(options());
    expect(choicesOf("Browser to view")).toEqual([["Backup", true]]);
    await user.click(choice("Ada"));
    expect(streams()).toEqual([]);
    expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
    await user.click(button("Open"));
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/12/browser/2",
      "-/api/nodes/12/browser/2",
      "+/api/nodes/9/browser/1",
    ]);
  });

  it("leaves out a bot without any browser, also the lead", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [benNode] }), CHAT, [1, 2]));
    await user.click(button("Screen"));
    expect(source()).toBe("Browser");
    expect(popup()).toHaveTextContent("Ben is not using the browseron Backup");
    expect(
      screen.queryByRole("group", { name: "Bot" }),
    ).not.toBeInTheDocument();
  });

  it("says so when no bot of the chat may use one", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [benNode] })));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    expect(popup()).toHaveTextContent("No browser for this chat’s bots");
    expect(
      screen.queryByRole("button", { name: "Open" }),
    ).not.toBeInTheDocument();
  });

  it("ends a live browser once closed to its bot, but not the computer", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [bothNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(button("Open"));
    expect(subject()).toBe("Ada · Den");

    rerender(panel({ ...engine, nodes: [{ ...bothNode, bot_ids: [2] }] }));
    expect(streams()).toEqual([]);
    expect(popup()).toHaveTextContent("Den is not open to Ada.");
    await user.click(choice("Computer"));
    await streaming("/api/nodes/5/screen");
    expect(subject()).toBe("Den");
  });
});

describe("choosing another node while one is shown", () => {
  it.each([
    { size: "small", role: "group" },
    { size: "large", role: "dialog" },
  ])(
    "leaves the screen for the other one, view-only, in the $size viewer",
    async ({ size, role }) => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode, otherNode] })));
      const { rfb } = await goLive(user);
      if (size === "large") {
        await user.click(button("Expand screen"));
      }

      await user.click(choice("Laptop"));
      expect(rfb.disconnected).toBe(true);
      await streaming("/api/nodes/6/screen");
      accept();
      const next = lastRfb();
      act(() => {
        next.emit("connect", {});
      });
      expect(sealed(next)).toBe(true);
      expect(next.focused).toBe(0);
      expect(subject()).toBe("Laptop");
      expect(
        screen.getByRole(role, { name: "Screen preview" }),
      ).toBeInTheDocument();
      expect(options()).toHaveFocus();
      await user.click(options());
      expect(choicesOf("Node to view")).toEqual([
        ["Studio", false],
        ["Laptop", true],
      ]);
      expect(FakeSocket.history).toEqual([
        "+/api/nodes/4/screen",
        "-/api/nodes/4/screen",
        "+/api/nodes/6/screen",
      ]);
    },
  );

  it("is offered as soon as there is another, also while the first is waited for", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(panel(engine));
    await startPreview(user);
    await user.click(options());
    const choices = () => screen.queryByRole("group", { name: "Node to view" });
    expect(choices()).not.toBeInTheDocument();

    rerender(panel({ ...engine, nodes: [screenNode, otherNode] }));
    expect(choices()).toBeInTheDocument();
    rerender(
      panel({
        ...engine,
        nodes: [{ ...screenNode, online: false }, otherNode],
      }),
    );
    expect(popup()).toHaveTextContent("Waiting for Studio");
    expect(streams()).toEqual([]);
    await user.click(choice("Laptop"));
    expect(viewed()).toBe("Screen of Laptop");
    await streaming("/api/nodes/6/screen");
  });
});

describe("choosing in the menu of a live browser", () => {
  const nodes = [
    screenNode,
    browserNode,
    // Allowed a browser, but offers none now.
    { ...otherBrowserNode, effective: 0 },
  ];
  const picker = menu;
  const path = () => window.location.pathname;

  /** Previews Ada's browser on Cloud in a group chat of Ada and Ben. */
  async function start(user: UserEvent) {
    render(panel(fakeEngine({ defaultBrowser: true, nodes }), CHAT, [1, 2]));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(choice("Cloud"));
    await user.click(button("Open"));
    const socket = accept();
    return socket;
  }

  it.each([
    { size: "small", role: "group" },
    { size: "large", role: "dialog" },
  ])(
    "changes the bot or the place, and keeps the other, in the $size viewer",
    async ({ size, role }) => {
      const user = userEvent.setup();
      const first = await start(user);
      if (size === "large") {
        await user.click(button("Expand screen"));
      }
      expect(picker()).not.toBeInTheDocument();
      expect(options()).toHaveAttribute("aria-expanded", "false");

      await user.click(options());
      expect(options()).toHaveAttribute("aria-expanded", "true");
      expect(choicesOf("Bot")).toEqual([
        ["Ada", true],
        ["Ben", false],
      ]);
      expect(choicesOf("Browser to view")).toEqual([
        ["Default browser", false],
        ["Cloud", true],
      ]);
      expect(button("Ada")).toHaveFocus();
      expect(first.closed).toBe(false);

      await user.click(choice("Ben"));
      expect(first.closed).toBe(true);
      expect(subject()).toBe("Ben · Cloud");
      expect(picker()).not.toBeInTheDocument();
      expect(options()).toHaveFocus();
      expect(path()).toBe("/chats/1/browser/9/bots/2");
      const second = accept();
      expect(second.sent).not.toContain('{"type":"take"}');

      await user.click(options());
      await user.click(choice("Default browser"));
      expect(subject()).toBe("Ben · Default browser");
      expect(path()).toBe("/chats/1/browser/default/bots/2");
      expect(
        screen.getByRole(role, { name: "Screen preview" }),
      ).toBeInTheDocument();
      expect(trigger()).toEqual({ pinned: true, open: true });
      expect(FakeSocket.history).toEqual([
        "+/api/nodes/9/browser/1",
        "-/api/nodes/9/browser/1",
        "+/api/nodes/9/browser/2",
        "-/api/nodes/9/browser/2",
        "+/api/browser/2",
      ]);

      // Standby offers what was chosen last.
      await user.click(choice("Stop preview"));
      expect(popup()).toHaveTextContent("Ben is not using the browser");
      expect(streams()).toEqual([]);
    },
  );

  it("only closes on the browser that is shown", async () => {
    const user = userEvent.setup();
    await start(user);
    await user.click(choice("Pin screen"));
    expect(path()).toBe("/chats/1");
    for (const shown of ["Ada", "Cloud"]) {
      await user.click(options());
      await user.click(button(shown));
      expect(picker()).not.toBeInTheDocument();
      expect(options()).toHaveFocus();
    }
    expect(subject()).toBe("Ada · Cloud");
    expect(trigger()).toEqual({ pinned: false, open: true });
    expect(path()).toBe("/chats/1");
    expect(FakeSocket.history).toEqual(["+/api/nodes/9/browser/1"]);
  });

  it("closes on Escape before the large view does, and keeps the small one", async () => {
    const user = userEvent.setup();
    await start(user);
    await user.click(button("Expand screen"));
    await user.click(options());
    await user.keyboard("{Escape}");
    expect(picker()).not.toBeInTheDocument();
    expect(options()).toHaveFocus();
    expect(button("Minimize screen")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(button("Expand screen")).toBeInTheDocument();

    await user.click(options());
    await user.keyboard("{Escape}");
    expect(picker()).not.toBeInTheDocument();
    expect(options()).toHaveFocus();
    expect(subject()).toBe("Ada · Cloud");
    expect(FakeSocket.history).toEqual(["+/api/nodes/9/browser/1"]);
  });

  it("is not there under control, as every press is for the page", async () => {
    const user = userEvent.setup();
    const first = await start(user);
    await user.click(button("Expand screen"));
    expect(options()).toBeInTheDocument();
    await user.click(button("Take control"));
    act(() => {
      first.answer({ type: "ok" });
    });
    // Nor does a shortcut of croffle act, wherever the focus is in the window.
    await user.keyboard("{Control>}{Shift>}D{/Shift}{/Control}");
    button("Close screen").focus();
    await user.keyboard("{Control>}{Shift>}D{/Shift}{/Control}");
    expect(trigger()).toEqual({ pinned: true, open: true });
    expect(
      screen.queryByRole("button", { name: /^Screen options/ }),
    ).not.toBeInTheDocument();
  });

  it("names the one there is when there is no other", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ defaultBrowser: true })));
    await user.click(button("Screen"));
    await user.click(button("Open"));
    await user.click(options());
    expect(choicesOf("Bot")).toEqual([["Ada", true]]);
    expect(choicesOf("Browser to view")).toEqual([["Default browser", true]]);
    await user.click(options());
    expect(picker()).not.toBeInTheDocument();
    expect(FakeSocket.history).toEqual(["+/api/browser/1"]);
  });

  it("closes when the view changes its size or source", async () => {
    const user = userEvent.setup();
    await start(user);
    for (const change of ["Expand screen", "Minimize screen", "Computer"]) {
      await user.click(options());
      expect(picker()).toBeInTheDocument();
      await user.click(button(change));
      expect(picker()).not.toBeInTheDocument();
    }
    expect(subject()).toBe("Studio");
  });
});

describe("resizing the small viewer", () => {
  const MIN = 192;
  const MAX = 640;
  /** The height of what is under the picture, in CSS px. */
  const UNDER = 60;
  /** The room at the top and the bottom of the page. */
  const GAP = 8;
  /** The width the page gives a viewer nobody resized, in CSS px. */
  let auto = 320;
  /**
   * The page: its size, the room at its sides, and how much lower than
   * `GAP` a viewer nobody moved up or down rests at the top.
   */
  let page = { width: 1024, height: 768, edge: 16, header: 0 };
  /** How far a drag shows the box from where it rests. */
  let carried = { x: 0, y: 0 };
  let bounds: HTMLStyleElement;

  const setPage = (next: typeof page) => {
    page = next;
    vi.stubGlobal("innerWidth", next.width);
    vi.stubGlobal("innerHeight", next.height);
  };

  /** Where `screen-float` rests the box, and a drag shows it from there. */
  const layout = (box: HTMLElement): DOMRect => {
    const px = (name: string, unset: number) => {
      const value = Number.parseFloat(box.style.getPropertyValue(name));
      return Number.isNaN(value) ? unset : value;
    };
    const corner = box.dataset["corner"] ?? "";
    const top = corner.startsWith("top");
    const width = Math.min(
      MAX,
      Math.max(MIN, px("--screen-preview-width", auto)),
    );
    const height = (width * 9) / 16 + UNDER;
    const x = Math.min(
      px("--screen-offset-x", 0),
      page.width - 2 * page.edge - width,
    );
    const y = Math.min(
      px("--screen-offset-y", top ? page.header : 0),
      page.height - 2 * GAP - height,
    );
    return new DOMRect(
      carried.x +
        (corner.endsWith("left")
          ? page.edge + x
          : page.width - page.edge - x - width),
      carried.y + (top ? GAP + y : page.height - GAP - y - height),
      width,
      height,
    );
  };

  // jsdom lays nothing out and animates nothing: this stands in for both.
  beforeEach(() => {
    auto = 320;
    carried = { x: 0, y: 0 };
    setPage({ width: 1024, height: 768, edge: 16, header: 0 });
    bounds = document.createElement("style");
    bounds.textContent = `[data-corner] {
      min-width: ${String(MIN)}px;
      max-width: ${String(MAX)}px;
    }`;
    document.head.append(bounds);
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        const box = this.closest<HTMLElement>("[data-corner]");
        if (box !== null) {
          const { x, y, width, height } = layout(box);
          // The picture lies at the top of the box, as wide as it is.
          return new DOMRect(
            x,
            y,
            width,
            this === box ? height : height - UNDER,
          );
        }
        // The header's button, at the upper right.
        return this.matches('button[aria-label="Screen"]')
          ? new DOMRect(page.width - 60, 12, 36, 36)
          : new DOMRect();
      },
    );
    HTMLElement.prototype.setPointerCapture = () => undefined;
    HTMLElement.prototype.releasePointerCapture = () => undefined;
    let running = 0;
    HTMLElement.prototype.animate = function (keyframes, options) {
      running += 1;
      const own = running;
      const shift = /translate\((-?[\d.]+)px, (-?[\d.]+)px\)/.exec(
        JSON.stringify(keyframes),
      );
      if (
        shift !== null &&
        typeof options === "object" &&
        options.fill === "forwards"
      ) {
        carried = { x: Number(shift[1]), y: Number(shift[2]) };
      }
      return {
        cancel: () => {
          if (own === running) {
            carried = { x: 0, y: 0 };
          }
        },
      } as unknown as Animation;
    };
  });

  afterEach(() => {
    bounds.remove();
    Reflect.deleteProperty(HTMLElement.prototype, "animate");
  });

  /** The small box, live or not yet. */
  const small = () =>
    screen.queryByRole("group", { name: "Screen preview" }) ??
    screen.getByRole("group", { name: "Screen" });
  const width = () => small().getBoundingClientRect().width;
  /** Where the upper left corner of the box shows. */
  const spot = () => {
    const { x, y } = small().getBoundingClientRect();
    return { x, y };
  };
  const handle = () =>
    screen.getByRole("separator", { name: "Resize screen preview" });
  const at = (clientX: number, more: PointerEventInit = {}) => ({
    pointerId: 1,
    isPrimary: true,
    button: 0,
    clientX,
    ...more,
  });
  /** Presses the handle and moves it by `by` px to the right, still held. */
  const pull = (by: number) => {
    fireEvent.pointerDown(handle(), at(500));
    fireEvent.pointerMove(handle(), at(500 + by));
  };
  /** Drags the handle by `by` px, with the click a browser ends it with. */
  const drag = (by: number) => {
    pull(by);
    fireEvent.pointerUp(handle(), at(500 + by));
    fireEvent.click(handle(), { detail: 1 });
  };
  const key = (name: string) => fireEvent.keyDown(handle(), { key: name });

  /** Opens the live computer, resting at the upper `side`. */
  async function openAt(side: "left" | "right") {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    await startPreview(user);
    if (side === "left") {
      fireEvent.keyDown(button("Move screen preview"), { key: "ArrowLeft" });
    }
    rests(side);
  }

  /** The box is at the top, against that side of the page. */
  const rests = (side: "left" | "right") => {
    const { left, right, top } = small().getBoundingClientRect();
    expect(top).toBe(GAP);
    expect(side === "left" ? left : page.width - right).toBe(page.edge);
  };

  /** The one connection made is still open, and the viewer where it was. */
  const undisturbed = (side: "left" | "right") => {
    expect(FakeSocket.history).toEqual(["+/api/nodes/4/screen"]);
    expect(novnc.FakeRfb.instances).toHaveLength(1);
    expect(lastRfb().keys).toEqual([]);
    rests(side);
    expect(trigger()).toEqual({ pinned: true, open: true });
  };

  it.each([
    { side: "right", inward: -1 },
    { side: "left", inward: 1 },
  ] as const)(
    "follows a drag of its free edge at the $side, within its bounds",
    async ({ side, inward }) => {
      await openAt(side);
      pull(60 * inward);
      expect(width()).toBe(380);
      fireEvent.pointerMove(handle(), at(500 + 40 * inward));
      expect(width()).toBe(360);
      fireEvent.pointerUp(handle(), at(500 + 40 * inward));
      fireEvent.pointerMove(handle(), at(500 + 90 * inward));
      expect(width()).toBe(360);

      drag(-20 * inward);
      expect(width()).toBe(340);
      drag(2000 * inward);
      expect(width()).toBe(MAX);
      drag(-2000 * inward);
      expect(width()).toBe(MIN);
      // Past a bound nothing is stored up that the next drag had to undo.
      drag(30 * inward);
      expect(width()).toBe(MIN + 30);
      undisturbed(side);
    },
  );

  it.each([
    { side: "right", grow: "ArrowLeft", shrink: "ArrowRight" },
    { side: "left", grow: "ArrowRight", shrink: "ArrowLeft" },
  ] as const)(
    "moves its free edge at the $side with the arrow keys, Home, and End",
    async ({ side, grow, shrink }) => {
      await openAt(side);
      handle().focus();
      key(grow);
      expect(width()).toBe(336);
      key(shrink);
      key(shrink);
      expect(width()).toBe(304);
      key("End");
      expect(width()).toBe(MAX);
      key(grow);
      expect(width()).toBe(MAX);
      expect(handle()).toHaveAttribute("aria-valuenow", String(MAX));
      key("Home");
      expect(width()).toBe(MIN);
      key(shrink);
      expect(width()).toBe(MIN);
      expect(handle()).toHaveAttribute("aria-valuenow", String(MIN));
      expect(handle()).toHaveAttribute("aria-valuemin", String(MIN));
      expect(handle()).toHaveAttribute("aria-valuemax", String(MAX));
      expect(handle()).toHaveFocus();
      undisturbed(side);
    },
  );

  it.each([
    [
      "the pointer is cancelled",
      () => fireEvent.pointerCancel(handle(), at(0)),
    ],
    [
      "its capture is lost",
      () => fireEvent.lostPointerCapture(handle(), at(0)),
    ],
    ["Escape is pressed", () => key("Escape")],
  ])(
    "goes back to the width before the drag when %s",
    async (_case, cancel) => {
      await openAt("right");
      pull(-100);
      expect(width()).toBe(420);
      cancel();
      fireEvent.pointerMove(handle(), at(300));
      fireEvent.pointerUp(handle(), at(300));
      // Nothing was chosen, so the page still decides.
      auto = 366;
      expect(width()).toBe(366);

      key("ArrowLeft");
      expect(width()).toBe(382);
      pull(-100);
      expect(width()).toBe(482);
      cancel();
      expect(width()).toBe(382);
      drag(-10);
      expect(width()).toBe(392);
      undisturbed("right");
    },
  );

  it("chooses nothing by a press, a drag back to its start, another button, or a second finger", async () => {
    await openAt("right");
    drag(0);
    pull(-50);
    fireEvent.pointerMove(handle(), at(500));
    fireEvent.pointerUp(handle(), at(500));
    fireEvent.pointerDown(handle(), at(500, { button: 2 }));
    fireEvent.pointerMove(handle(), at(400));
    fireEvent.pointerUp(handle(), at(400));
    fireEvent.pointerDown(
      handle(),
      at(500, { pointerId: 2, isPrimary: false }),
    );
    fireEvent.pointerMove(handle(), at(400, { pointerId: 2 }));
    fireEvent.pointerUp(handle(), at(400, { pointerId: 2 }));
    auto = 366;
    expect(width()).toBe(366);

    // Another finger neither moves nor ends the drag of the first.
    pull(-20);
    fireEvent.pointerMove(handle(), at(100, { pointerId: 2 }));
    fireEvent.pointerUp(handle(), at(100, { pointerId: 2 }));
    expect(width()).toBe(386);
    fireEvent.pointerMove(handle(), at(460));
    expect(width()).toBe(406);
    undisturbed("right");
  });

  it("goes back to the width of the page on a double click", async () => {
    await openAt("right");
    drag(-100);
    expect(width()).toBe(420);
    fireEvent.doubleClick(handle());
    expect(width()).toBe(320);
    auto = 366;
    expect(width()).toBe(366);
    undisturbed("right");
  });

  it("keeps its width over the large view, the other source, and Close screen, but not in another chat", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({
      defaultBrowser: true,
      nodes: [screenNode, browserNode],
    });
    const { rerender } = render(panel(engine));
    await startPreview(user);
    drag(-80);
    expect(width()).toBe(400);

    await user.click(choice("Browser"));
    expect(subject()).toBe("Ada · Default browser");
    expect(width()).toBe(400);
    key("ArrowLeft");
    expect(width()).toBe(416);

    // Large, it has a size of its own; the source changes there as well.
    await user.click(button("Expand screen"));
    expect(screen.queryByRole("separator")).not.toBeInTheDocument();
    await user.click(choice("Computer"));
    await streaming("/api/nodes/4/screen");
    await user.click(button("Minimize screen"));
    expect(width()).toBe(416);
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/4/screen",
      "-/api/nodes/4/screen",
      "+/api/browser/1",
      "-/api/browser/1",
      "+/api/nodes/4/screen",
    ]);

    await user.click(button("Close screen"));
    await startPreview(user);
    expect(width()).toBe(416);

    openChat(2n);
    rerender(panel(engine, 2n));
    await startPreview(user);
    expect(width()).toBe(320);
  });

  describe("and moving it", () => {
    /** The picture, live or not yet, which moves the box. */
    const surface = () =>
      screen.getByRole("button", {
        name: "Move screen preview",
      });

    /** Presses the picture. */
    const press = (pointerType = "mouse") =>
      fireEvent.pointerDown(surface(), at(500, { clientY: 300, pointerType }));
    /** Moves the pointer to `x`, `y` px from where it was pressed. */
    const move = (x: number, y: number, pointerType = "mouse") =>
      fireEvent.pointerMove(
        surface(),
        at(500 + x, { clientY: 300 + y, pointerType }),
      );
    /** Lets go there, with the click a browser ends it with. */
    const release = (x: number, y: number, pointerType = "mouse") => {
      fireEvent.pointerUp(
        surface(),
        at(500 + x, { clientY: 300 + y, pointerType }),
      );
      fireEvent.click(surface(), { detail: 1 });
    };
    /** Drags the box until it shows at `x`, `y`, and lets go of it. */
    const drop = (x: number, y: number, pointerType = "mouse") => {
      const from = spot();
      press(pointerType);
      move(x - from.x, y - from.y, pointerType);
      release(x - from.x, y - from.y, pointerType);
    };

    it.each([
      { state: "on standby", live: false, pointerType: "touch" },
      { state: "live", live: true, pointerType: "mouse" },
    ])(
      "stays wherever a $pointerType lets go of it, $state",
      async ({ live, pointerType }) => {
        const user = userEvent.setup();
        render(panel(fakeEngine({ nodes: [screenNode] })));
        if (live) {
          await goLive(user);
        } else {
          await user.click(button("Screen"));
        }
        const box = small();
        const { length } = FakeSocket.instances;
        for (const place of [
          { x: 40, y: 30 },
          { x: 652, y: 21 },
          // The middle of the page, then beside it in each quarter.
          { x: 352, y: 264 },
          { x: 300, y: 200 },
          { x: 420, y: 210 },
          { x: 290, y: 300 },
          { x: 430, y: 310 },
          // The very bottom, and a little above it.
          { x: 352, y: 520 },
          { x: 100, y: 519 },
          { x: 688, y: 500 },
          { x: 16, y: 8 },
        ]) {
          drop(place.x, place.y, pointerType);
          expect(spot()).toEqual(place);
        }
        // None of it was a press on the picture, or on anything else.
        expect(small()).toBe(box);
        expect(FakeSocket.instances).toHaveLength(length);
        expect(streams()).toHaveLength(length);
      },
    );

    it("follows the pointer without a jump, from the slop to the release", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      const { rfb } = await goLive(user);
      const from = spot();
      const moved = (x: number, y: number) => ({
        x: from.x + x,
        y: from.y + y,
      });
      press();
      move(-3, 3);
      expect(spot()).toEqual(from);
      move(-10, 4);
      expect(spot()).toEqual(moved(-10, 4));
      move(-300, 200);
      expect(spot()).toEqual(moved(-300, 200));
      // The release may be further on than the last move.
      release(-310, 210);
      expect(spot()).toEqual(moved(-310, 210));

      // A short drag is one too, from where the box is now.
      press();
      move(8, -7);
      release(8, -7);
      expect(spot()).toEqual(moved(-302, 203));
      expect(button("Expand screen")).toBeInTheDocument();
      expect(sealed(rfb)).toBe(true);
      expect(rfb.focused).toBe(0);
      expect(rfb.keys).toEqual([]);
      expect(FakeSocket.history).toEqual(["+/api/nodes/4/screen"]);
    });

    it("stops at the edges, and moves on from there", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      for (const [x, y, place] of [
        [-900, 2000, { x: 16, y: 520 }],
        [3000, 1500, { x: 688, y: 520 }],
        [2500, -700, { x: 688, y: 8 }],
        [-50, -60, { x: 16, y: 8 }],
        [330, 4000, { x: 330, y: 520 }],
      ] as const) {
        drop(x, y);
        expect(spot()).toEqual(place);
      }
      press();
      move(10, -20);
      expect(spot()).toEqual({ x: 340, y: 500 });
      release(10, -20);
      expect(spot()).toEqual({ x: 340, y: 500 });
    });

    it.each([
      [
        "the pointer is cancelled",
        () => fireEvent.pointerCancel(surface(), at(0)),
      ],
      [
        "its capture is lost",
        () => fireEvent.lostPointerCapture(surface(), at(0)),
      ],
    ])("goes back to where it was when %s", async (_case, cancel) => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await goLive(user);
      drop(300, 200);
      press();
      move(200, 150);
      expect(spot()).toEqual({ x: 500, y: 350 });
      cancel();
      expect(spot()).toEqual({ x: 300, y: 200 });
      move(250, 160);
      fireEvent.pointerUp(surface(), at(750, { clientY: 460 }));
      expect(spot()).toEqual({ x: 300, y: 200 });
      expect(button("Expand screen")).toBeInTheDocument();
    });

    it("expands on a press that hardly moves, also right after a drag", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await goLive(user);
      drop(300, 200);
      expect(button("Expand screen")).toBeInTheDocument();
      press();
      move(2, -3);
      release(2, -3);
      expect(button("Minimize screen")).toBeInTheDocument();
      await user.click(button("Minimize screen"));
      expect(spot()).toEqual({ x: 300, y: 200 });
    });

    it("ignores another button and a second finger", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await goLive(user);
      drop(300, 200);
      fireEvent.pointerDown(surface(), at(500, { clientY: 300, button: 2 }));
      move(80, 80);
      expect(spot()).toEqual({ x: 300, y: 200 });

      press("touch");
      move(40, 30, "touch");
      const second = { clientY: 0, pointerId: 2, isPrimary: false };
      fireEvent.pointerDown(surface(), at(0, second));
      fireEvent.pointerMove(surface(), at(90, second));
      fireEvent.pointerUp(surface(), at(90, second));
      expect(spot()).toEqual({ x: 340, y: 230 });
      release(50, 60, "touch");
      expect(spot()).toEqual({ x: 350, y: 260 });
    });

    it("is moved by the row under the picture, whose buttons are pressed only without a drag", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await startPreview(user);
      const from = spot();
      const expand = button("Expand screen");
      fireEvent.pointerDown(expand, at(900, { clientY: 200 }));
      fireEvent.pointerMove(expand, at(600, { clientY: 300 }));
      fireEvent.pointerUp(expand, at(600, { clientY: 300 }));
      fireEvent.click(expand, { detail: 1 });
      expect(spot()).toEqual({ x: from.x - 300, y: from.y + 100 });
      expect(button("Expand screen")).toBe(expand);

      fireEvent.pointerDown(expand, at(600, { clientY: 300 }));
      fireEvent.pointerUp(expand, at(600, { clientY: 300 }));
      fireEvent.click(expand, { detail: 1 });
      expect(button("Minimize screen")).toBeInTheDocument();
    });

    it("goes to the edge on the side of an arrow key, and no other way", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await goLive(user);
      for (const [name, place] of [
        ["ArrowLeft", { x: 16, y: 200 }],
        ["ArrowRight", { x: 688, y: 200 }],
        ["ArrowUp", { x: 300, y: 8 }],
        ["ArrowDown", { x: 300, y: 520 }],
      ] as const) {
        drop(300, 200);
        for (let time = 0; time < 2; time += 1) {
          fireEvent.keyDown(surface(), { key: name });
          expect(spot()).toEqual(place);
        }
      }
      expect(button("Expand screen")).toBeInTheDocument();
      expect(lastRfb().keys).toEqual([]);
    });

    it("is resized by the edge toward the middle, and the others hold still", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      drop(400, 200);
      drag(-80);
      expect(width()).toBe(400);
      expect(spot()).toEqual({ x: 320, y: 200 });

      drop(200, 200);
      drag(80);
      expect(width()).toBe(480);
      expect(spot()).toEqual({ x: 200, y: 200 });
    });

    it("keeps its distance from the nearest corner in another size of page", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      drop(600, 400);
      const resize = (width: number, height: number) => {
        setPage({ ...page, width, height });
        fireEvent(window, new Event("resize"));
      };
      resize(700, 500);
      expect(spot()).toEqual({ x: 276, y: 132 });
      // Too small for that, and then large again.
      resize(360, 270);
      expect(spot()).toEqual({ x: 16, y: 8 });
      resize(1024, 768);
      expect(spot()).toEqual({ x: 600, y: 400 });
    });

    it("keeps its place through the other source, the large view, and a takeover", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ defaultBrowser: true, nodes: [screenNode] })));
      const { rfb } = await goLive(user);
      const place = { x: 300, y: 200 };
      drop(place.x, place.y);
      await user.click(button("Expand screen"));
      await user.click(button("Take over"));
      // Presses on the picture are for the screen now, and move nothing.
      const canvas = rfb.target.querySelector("canvas");
      if (canvas === null) throw new Error("no canvas");
      fireEvent.pointerDown(canvas, at(500, { clientY: 100 }));
      fireEvent.pointerMove(canvas, at(100, { clientY: 500 }));
      fireEvent.pointerUp(canvas, at(100, { clientY: 500 }));
      expect(rfb.viewOnly).toBe(false);

      await user.click(button("Minimize screen"));
      expect(spot()).toEqual(place);
      expect(sealed(rfb)).toBe(true);
      expect(rfb.keys).toEqual([]);

      await user.click(choice("Browser"));
      expect(subject()).toBe("Ada · Default browser");
      expect(spot()).toEqual(place);
      await user.click(button("Expand screen"));
      await user.click(choice("Computer"));
      await streaming("/api/nodes/4/screen");
      await user.click(button("Minimize screen"));
      expect(spot()).toEqual(place);
    });

    it("goes to the corner a bot was allowed to choose, from anywhere", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      for (const [corner, place] of [
        ["top-left", { x: 16, y: 8 }],
        ["top-right", { x: 688, y: 8 }],
        ["bottom-left", { x: 16, y: 520 }],
        ["bottom-right", { x: 688, y: 520 }],
      ] as const) {
        drop(300, 200);
        await act(async () => {
          await applyLocal({ op: "screen_view", corner });
        });
        expect(spot()).toEqual(place);
      }
    });

    it("starts below the chat header on a phone, and lies over it only by hand", async () => {
      auto = 352;
      setPage({ width: 376, height: 812, edge: 12, header: 72 });
      const user = userEvent.setup();
      render(panel(fakeEngine({ defaultBrowser: true, nodes: [screenNode] })));
      await startPreview(user);
      expect(spot()).toEqual({ x: 12, y: 80 });
      fireEvent.keyDown(surface(), { key: "ArrowLeft" });
      expect(spot()).toEqual({ x: 12, y: 80 });

      drop(12, 60);
      expect(spot()).toEqual({ x: 12, y: 60 });
      drop(12, 277);
      expect(spot()).toEqual({ x: 12, y: 277 });
      fireEvent.keyDown(surface(), { key: "ArrowDown" });
      expect(spot()).toEqual({ x: 12, y: 546 });
      fireEvent.keyDown(surface(), { key: "ArrowUp" });
      expect(spot()).toEqual({ x: 12, y: 8 });
      await user.click(choice("Browser"));
      await user.click(button("Expand screen"));
      await user.click(button("Minimize screen"));
      expect(spot()).toEqual({ x: 12, y: 8 });

      await user.click(button("Close screen"));
      await startPreview(user);
      expect(spot()).toEqual({ x: 12, y: 80 });
    });

    it("takes the header's button out of the way only while it covers it", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      // tokens.css hides the button by this.
      const covers = () => small().hasAttribute("data-over-trigger");
      expect(covers()).toBe(true);
      // Still at the upper right, but below it, and then beside it.
      drop(688, 60);
      expect(covers()).toBe(false);
      drop(600, 8);
      expect(covers()).toBe(false);
      drop(660, 20);
      expect(covers()).toBe(true);
      fireEvent.keyDown(surface(), { key: "ArrowDown" });
      expect(covers()).toBe(false);
    });

    it.each([
      {
        kind: "Computer",
        pointerType: "mouse",
        path: "/api/nodes/4/screen",
      },
      { kind: "Browser", pointerType: "touch", path: "/api/browser/1" },
    ])(
      "shows the $kind in the same box, where and as wide as a $pointerType left it",
      async ({ kind, pointerType, path }) => {
        const user = userEvent.setup();
        render(
          panel(fakeEngine({ defaultBrowser: true, nodes: [screenNode] })),
        );
        await user.click(button("Screen"));
        await user.click(choice(kind));
        const box = small();
        drop(20, 450, pointerType);
        // Its free edge is the right one now, and it grows upward.
        drag(80);
        expect(width()).toBe(400);
        expect(spot()).toEqual({ x: 20, y: 405 });
        expect(popup()).toBe(box);
        expect(FakeSocket.instances).toHaveLength(0);

        await user.click(button("Open"));
        await streaming(path);
        expect(screen.getByRole("group", { name: "Screen preview" })).toBe(box);
        expect(spot()).toEqual({ x: 20, y: 405 });
        expect(width()).toBe(400);
        expect(button("Move screen preview")).toHaveFocus();
        expect(source()).toBe(kind);
        expect(FakeSocket.history).toEqual([`+${path}`]);
      },
    );

    it.each<{ state: string; preview: boolean; nodes: NodeInfo[] }>([
      { state: "a preview is offered", preview: false, nodes: [screenNode] },
      { state: "there is nothing to preview", preview: false, nodes: [] },
      {
        state: "a preview waits for its node",
        preview: true,
        nodes: [{ ...screenNode, online: false }],
      },
    ])(
      "takes the arrow keys while $state, and stays there",
      async ({ preview, nodes }) => {
        const user = userEvent.setup();
        const engine = fakeEngine({ nodes: [screenNode] });
        const { rerender } = render(
          panel(preview ? engine : { ...engine, nodes }),
        );
        if (preview) {
          await startPreview(user);
          rerender(panel({ ...engine, nodes }));
        } else {
          await user.click(button("Screen"));
        }
        const { length } = FakeSocket.instances;
        const box = small();
        expect(popup()).toBe(box);

        act(() => {
          surface().focus();
        });
        await user.keyboard("{ArrowDown}");
        expect(spot()).toEqual({ x: 688, y: 520 });
        await user.keyboard("{ArrowLeft}");
        expect(spot()).toEqual({ x: 16, y: 520 });
        await user.keyboard("{ArrowUp}");
        expect(spot()).toEqual({ x: 16, y: 8 });
        expect(surface()).toHaveFocus();
        key("ArrowRight");
        expect(width()).toBe(336);
        expect(popup()).toBe(box);
        expect(FakeSocket.instances).toHaveLength(length);

        // The node is there again, or for the first time.
        rerender(panel(engine));
        if (!preview) {
          await user.click(button("Open"));
        }
        expect(viewed()).toBe("Screen of Studio");
        expect(small()).toBe(box);
        expect(spot()).toEqual({ x: 16, y: 8 });
        expect(width()).toBe(336);
      },
    );

    it("connects only on Preview, not by a press, a drag, or another choice", async () => {
      const user = userEvent.setup();
      render(
        panel(
          fakeEngine({
            defaultBrowser: true,
            nodes: [screenNode, otherNode, browserNode],
          }),
        ),
      );
      await user.click(button("Screen"));
      await user.click(surface());
      await user.dblClick(surface());
      await user.pointer({ keys: "[TouchA]", target: surface() });
      act(() => {
        surface().focus();
      });
      await user.keyboard("{Enter} ");
      drop(600, 450);
      drag(-40);
      fireEvent.doubleClick(handle());
      await user.click(choice("Laptop"));
      await user.click(choice("Browser"));
      await user.click(choice("Cloud"));
      await user.click(choice("Computer"));
      expect(popup()).toHaveTextContent("The screen of Laptop can be viewed");
      expect(FakeSocket.instances).toHaveLength(0);

      await user.click(button("Open"));
      await streaming("/api/nodes/6/screen");
    });

    it("keeps its place through a source it cannot show", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await startPreview(user);
      const box = small();
      drop(400, 450);
      key("ArrowLeft");
      const unmoved = () => {
        expect(small()).toBe(box);
        expect(spot()).toEqual({ x: 384, y: 441 });
        expect(width()).toBe(336);
      };

      await user.click(choice("Browser"));
      expect(popup()).toHaveTextContent("browser service");
      unmoved();
      await user.click(choice("Computer"));
      expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
      unmoved();
      await user.click(button("Open"));
      expect(viewed()).toBe("Screen of Studio");
      unmoved();
    });

    it.each([
      {
        kind: "Computer",
        picks: ["Laptop"],
        offered: "The screen of Laptop can be viewed",
        path: "/api/nodes/6/screen",
      },
      {
        kind: "Browser",
        picks: ["Ben", "Backup"],
        offered: "Ben is not using the browseron Backup",
        path: "/api/nodes/12/browser/2",
      },
    ])(
      "goes from the $kind back to standby with Stop preview, same place and choice",
      async ({ kind, picks, offered, path }) => {
        const user = userEvent.setup();
        const nodes = [screenNode, otherNode, browserNode, otherBrowserNode];
        render(
          panel(fakeEngine({ defaultBrowser: true, nodes }), CHAT, [1, 2]),
        );
        await user.click(button("Screen"));
        await user.click(choice(kind));
        for (const pick of picks) {
          await user.click(choice(pick));
        }
        await user.click(button("Open"));
        await streaming(path);
        const box = small();
        drop(400, 200);
        key("ArrowLeft");
        const place = { x: 384, y: 200 };
        expect(spot()).toEqual(place);

        await user.click(choice("Stop preview"));
        expect(streams()).toEqual([]);
        expect(popup()).toBe(box);
        expect(popup()).toHaveTextContent(offered);
        expect(spot()).toEqual(place);
        expect(width()).toBe(336);
        expect(button("Open")).toHaveFocus();
        expect(trigger()).toEqual({ pinned: true, open: true });
        expect(
          screen.queryByRole("button", { name: "Stop preview" }),
        ).not.toBeInTheDocument();

        await user.click(button("Open"));
        await streaming(path);
        expect(small()).toBe(box);
        expect(popup()).not.toBeInTheDocument();
        expect(spot()).toEqual(place);
        expect(width()).toBe(336);
        expect(FakeSocket.history).toEqual([
          `+${path}`,
          `-${path}`,
          `+${path}`,
        ]);
      },
    );

    it("starts in its first place, as wide as before, once closed", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      drop(300, 200);
      key("ArrowRight");
      expect(spot()).toEqual({ x: 300, y: 200 });
      expect(width()).toBe(336);

      await user.click(button("Close screen"));
      await user.click(button("Screen"));
      expect(spot()).toEqual({ x: 672, y: 8 });
      expect(width()).toBe(336);
    });

    it.each([
      ["Preview", () => button("Open")],
      ["the picture", surface],
      ["the resize edge", handle],
      ["the status", options],
      ["the header's button", () => button("Screen")],
    ])("closes on Escape from %s", async (_place, element) => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      act(() => {
        element().focus();
      });
      await user.keyboard("{Escape}");
      expect(popup()).not.toBeInTheDocument();
      expect(trigger()).toEqual(CLOSED);
      expect(button("Screen")).toHaveFocus();
      expect(FakeSocket.instances).toHaveLength(0);
    });

    it("cancels only the resize on the first Escape", async () => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes: [screenNode] })));
      await user.click(button("Screen"));
      pull(-50);
      expect(width()).toBe(370);
      key("Escape");
      expect(width()).toBe(320);
      expect(popup()).toBeInTheDocument();
      key("Escape");
      expect(popup()).not.toBeInTheDocument();
    });

    it("holds the focus on the picture when what had it goes away", async () => {
      const user = userEvent.setup();
      const engine = fakeEngine({ nodes: [screenNode] });
      const lost = { ...engine, nodes: [{ ...screenNode, online: false }] };
      const { rerender } = render(panel(lost));
      await user.click(button("Screen"));
      expect(surface()).toHaveFocus();
      rerender(panel(engine));
      expect(surface()).toHaveFocus();

      act(() => {
        button("Open").focus();
      });
      rerender(panel(lost));
      expect(surface()).toHaveFocus();

      rerender(panel(engine));
      await user.click(button("Open"));
      expect(button("Move screen preview")).toHaveFocus();
      rerender(panel(lost));
      expect(popup()).toHaveTextContent("Waiting for Studio");
      expect(surface()).toHaveFocus();
      rerender(panel(engine));
      expect(button("Move screen preview")).toHaveFocus();
    });
  });
});

describe("beside the chat", () => {
  /** The room the workspace has for the window, as PaneColumns tells it. */
  const offer = (width: number | null) => {
    act(() => {
      offerDock(width);
    });
  };
  const docked = () => screen.queryByRole("region", { name: "Screen preview" });

  beforeEach(() => {
    offerDock(700);
  });
  afterEach(() => {
    offerDock(null);
  });

  it("keeps the chat in use, and one connection through every layout", async () => {
    const user = userEvent.setup();
    render(
      <>
        <Button>Chat</Button>
        {panel(fakeEngine({ nodes: [screenNode] }))}
      </>,
    );
    const { rfb } = await goLive(user);
    await user.click(button("Expand screen"));
    const box = docked();
    expect(box).toHaveFocus();
    expect(button("Screen").closest("[inert]")).toBeNull();
    await user.click(button("Chat"));
    expect(button("Chat")).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(docked()).toBe(box);

    // Without room it covers the page, and takes the focus from there.
    offer(null);
    expect(screen.getByRole("dialog", { name: "Screen preview" })).toBe(box);
    expect(box).toHaveFocus();
    offer(500);
    expect(docked()).toBe(box);
    expect(box).toHaveFocus();

    await user.click(button("Fill the window"));
    expect(button("Put beside the chat")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(docked()).toBe(box);
    await user.keyboard("{Escape}");
    expect(screen.getByRole("group", { name: "Screen preview" })).toBe(box);
    expect(button("Move screen preview")).toHaveFocus();
    expect(rfb.disconnected).toBe(false);
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("leaves the focus in the chat when a bot was allowed to expand it", async () => {
    const user = userEvent.setup();
    render(
      <>
        <Button>Chat</Button>
        {panel(fakeEngine({ nodes: [screenNode] }))}
      </>,
    );
    await goLive(user);
    await user.click(button("Chat"));
    for (const size of ["large", "small"]) {
      await act(async () => {
        await applyLocal({ op: "screen_view", size });
      });
      expect(docked() === null).toBe(size === "small");
      expect(button("Chat")).toHaveFocus();
    }
  });
});

describe("Stop preview", () => {
  it("leaves the large view, and Open starts view-only", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb, socket } = await goLive(user);
    await user.click(button("Expand screen"));
    await user.click(choice("Stop preview"));
    expect(rfb.disconnected).toBe(true);
    expect(socket.closed).toBe(true);
    expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
    expect(button("Open")).toHaveFocus();
    expect(
      screen.queryByRole("button", { name: "Minimize screen" }),
    ).not.toBeInTheDocument();

    await user.click(button("Open"));
    await streaming("/api/nodes/4/screen");
    accept();
    const next = lastRfb();
    act(() => {
      next.emit("connect", {});
    });
    expect(sealed(next)).toBe(true);
    expect(button("Expand screen")).toBeInTheDocument();
    expect(controls()).toEqual([]);
  });

  it("no longer waits for a lost node, and does not connect when it is back", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(panel(engine));
    await startPreview(user);
    rerender(panel({ ...engine, nodes: [{ ...screenNode, online: false }] }));
    await user.click(choice("Stop preview"));
    expect(popup()).toHaveTextContent(
      "No node allowed to use Screen is online",
    );
    expect(button("Move screen preview")).toHaveFocus();

    rerender(panel(engine));
    expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("goes back to standby from a stream that broke off", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await startPreview(user);
    act(() => {
      rfb.emit("disconnect", { clean: false });
    });
    await user.click(choice("Stop preview"));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
    expect(button("Open")).toHaveFocus();
    expect(FakeSocket.instances).toHaveLength(1);
  });
});

describe("what a bot was allowed to do with the window", () => {
  const allow = (body: object) =>
    act(async () => {
      await applyLocal(body);
    });
  const small = () => screen.getByRole("group", { name: "Screen preview" });

  it("changes the window as the user could, without a new connection", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    await expect(allow({ op: "screen_view", width: 400 })).rejects.toThrow(
      "Nothing open",
    );
    await user.click(button("Screen"));
    await expect(allow({ op: "screen_view", size: "large" })).rejects.toThrow(
      "No live screen",
    );
    await user.click(button("Screen"));
    await goLive(user);

    await allow({
      op: "screen_view",
      corner: "bottom-left",
      width: 400,
      pinned: false,
    });
    expect(small().style.getPropertyValue("--screen-preview-width")).toBe(
      "400px",
    );
    expect(choice("Pin screen")).toHaveAttribute("aria-pressed", "false");
    await allow({ op: "screen_view", size: "large" });
    expect(button("Minimize screen")).toBeInTheDocument();
    await allow({ op: "screen_view", size: "small", width: null });
    expect(small().style.getPropertyValue("--screen-preview-width")).toBe("");
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("leaves taking control to the user's own press", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await goLive(user);
    await expect(allow({ op: "return_control" })).rejects.toThrow(
      "do not have control",
    );
    // Small, there is no control to offer, and it does not grow by itself.
    await expect(allow({ op: "offer_takeover" })).rejects.toThrow(
      "Make the screen large first",
    );
    expect(button("Expand screen")).toBeInTheDocument();

    await allow({ op: "screen_view", size: "large" });
    await allow({ op: "offer_takeover" });
    expect(button("Take over")).toHaveFocus();
    expect(sealed(rfb)).toBe(true);

    await user.keyboard("{Enter}");
    expect(sealed(rfb)).toBe(false);
    await allow({ op: "return_control" });
    expect(sealed(rfb)).toBe(true);

    await user.click(button("Take over"));
    expect(sealed(rfb)).toBe(false);
    await allow({ op: "screen_view", size: "small" });
    expect(sealed(rfb)).toBe(true);
    expect(controls()).toEqual([]);
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("connects again and closes", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    await expect(allow({ op: "close_screen" })).rejects.toThrow("No screen");
    await goLive(user);
    await allow({ op: "reconnect_screen" });
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(2);
    });
    await allow({ op: "close_screen" });
    expect(screen.queryByRole("group", { name: "Screen preview" })).toBeNull();
  });
});

describe("the default browser", () => {
  it("opens without any node, and asks for none", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ defaultBrowser: true })));
    await user.click(button("Screen"));
    expect(source()).toBe("Browser");
    expect(popup()).toHaveTextContent("Ada is not using the browser");
    expect(popup()).not.toHaveTextContent(/node|pair|allow|settings/i);
    expect(
      screen.queryByRole("group", { name: "Browser to view" }),
    ).not.toBeInTheDocument();
    expect(FakeSocket.instances).toHaveLength(0);

    await user.click(button("Open"));
    expect(subject()).toBe("Ada · Default browser");
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(lastSocket().url).not.toContain(KEY);
  });

  it("is no computer to view", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ defaultBrowser: true })));
    await user.click(button("Screen"));
    await user.click(choice("Computer"));
    expect(popup()).toHaveTextContent("No nodes yet");
    expect(
      screen.queryByRole("button", { name: "Open" }),
    ).not.toBeInTheDocument();
  });

  it("is not offered while the engine is offline", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ defaultBrowser: true, status: "offline" })));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    expect(popup()).toHaveTextContent("offline");
    expect(
      screen.queryByRole("button", { name: "Open" }),
    ).not.toBeInTheDocument();
  });

  it("comes first, beside every node that has a browser, whatever its name", async () => {
    const user = userEvent.setup();
    render(
      panel(
        fakeEngine({
          defaultBrowser: true,
          nodes: [
            screenNode,
            { ...browserNode, name: "croffle-browser" },
            otherBrowserNode,
          ],
        }),
      ),
    );
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(options());
    expect(choicesOf("Browser to view")).toEqual([
      ["Default browser", true],
      ["croffle-browser", false],
      ["Backup", false],
    ]);

    await user.click(choice("Backup"));
    expect(popup()).toHaveTextContent("Ada is not using the browseron Backup");
    await user.click(choice("Default browser"));
    expect(popup()).toHaveTextContent("Ada is not using the browser");
    await user.click(choice("Backup"));
    await user.click(button("Open"));
    expect(FakeSocket.history).toEqual(["+/api/nodes/12/browser/1"]);
  });

  it("belongs to the chosen bot and is kept over a look at the computer", async () => {
    const user = userEvent.setup();
    render(
      panel(
        fakeEngine({ defaultBrowser: true, nodes: [screenNode, browserNode] }),
        CHAT,
        [1, 2],
      ),
    );
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(choice("Ben"));
    await user.click(button("Open"));
    expect(subject()).toBe("Ben · Default browser");

    await user.click(choice("Computer"));
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Browser"));
    expect(FakeSocket.history).toEqual([
      "+/api/browser/2",
      "-/api/browser/2",
      "+/api/nodes/4/screen",
      "-/api/nodes/4/screen",
      "+/api/browser/2",
    ]);
  });

  it.each([
    { size: "small", role: "group" },
    { size: "large", role: "dialog" },
  ])(
    "gives way to a node's browser and back in the $size viewer",
    async ({ size, role }) => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ defaultBrowser: true, nodes: [browserNode] })));
      await user.click(button("Screen"));
      await user.click(button("Open"));
      if (size === "large") {
        await user.click(button("Expand screen"));
      }
      await user.click(options());
      expect(choicesOf("Browser to view")).toEqual([
        ["Default browser", true],
        ["Cloud", false],
      ]);

      await user.click(choice("Cloud"));
      expect(subject()).toBe("Ada · Cloud");
      expect(trigger()).toEqual({ pinned: true, open: true });
      await user.click(options());
      expect(choicesOf("Browser to view")).toEqual([
        ["Default browser", false],
        ["Cloud", true],
      ]);

      await user.click(choice("Default browser"));
      expect(subject()).toBe("Ada · Default browser");
      expect(
        screen.getByRole(role, { name: "Screen preview" }),
      ).toBeInTheDocument();
      expect(FakeSocket.history).toEqual([
        "+/api/browser/1",
        "-/api/browser/1",
        "+/api/nodes/9/browser/1",
        "-/api/nodes/9/browser/1",
        "+/api/browser/1",
      ]);
    },
  );

  it("is waited for when lost, and gives way to a node only by hand", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ defaultBrowser: true, nodes: [browserNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(button("Open"));
    const lost: Engine = { ...engine, defaultBrowser: false };
    rerender(panel(lost));
    expect(popup()).toHaveTextContent(
      "Waiting for Ada's default browser to come back.",
    );
    expect(streams()).toEqual([]);

    rerender(panel(engine));
    expect(subject()).toBe("Ada · Default browser");
    rerender(panel(lost));
    await user.click(choice("Cloud"));
    expect(subject()).toBe("Ada · Cloud");
    expect(FakeSocket.history).toEqual([
      "+/api/browser/1",
      "-/api/browser/1",
      "+/api/browser/1",
      "-/api/browser/1",
      "+/api/nodes/9/browser/1",
    ]);
  });

  it("does not stand in for a node's browser that was lost", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ defaultBrowser: true, nodes: [browserNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(choice("Cloud"));
    await user.click(button("Open"));
    rerender(
      panel({
        ...engine,
        nodes: [{ ...browserNode, effective: 0, online: false }],
      }),
    );
    expect(popup()).toHaveTextContent(
      "Waiting for Ada's browser on Cloud to come back.",
    );
    expect(streams()).toEqual([]);

    await user.click(choice("Default browser"));
    expect(subject()).toBe("Ada · Default browser");
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/9/browser/1",
      "-/api/nodes/9/browser/1",
      "+/api/browser/1",
    ]);
  });
});

describe("switching the live computer to a browser", () => {
  const awayNode: NodeInfo = { ...browserNode, effective: 0, online: false };

  /** The popup asks first: it names what it offers and nothing is connected. */
  const expectOffer = (offered: string) => {
    expect(subject()).toBeNull();
    expect(streams()).toEqual([]);
    expect(source()).toBe("Browser");
    expect(popup()).toHaveTextContent(offered);
    expect(button("Open")).toBeEnabled();
  };

  it.each([
    {
      count: "the only node",
      nodes: [screenNode, browserNode],
      pick: null,
      picked: "Ada · Cloud",
      path: "/api/nodes/9/browser/1",
    },
    {
      count: "one of two nodes",
      nodes: [screenNode, browserNode, otherBrowserNode],
      pick: "Backup",
      picked: "Ada · Backup",
      path: "/api/nodes/12/browser/1",
    },
  ])(
    "asks before the browser of $count without a default one, then comes back to it",
    async ({ nodes, pick, picked, path }) => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes })));
      await startPreview(user);
      await user.click(choice("Browser"));
      expectOffer("Ada is not using the browseron Cloud");
      expect(trigger()).toEqual({ pinned: true, open: true });
      expect(options()).toHaveFocus();

      if (pick !== null) {
        await user.click(choice(pick));
        expectOffer("Ada is not using the browseron Backup");
      }
      await user.click(button("Open"));
      expect(subject()).toBe(picked);

      await user.click(choice("Computer"));
      await streaming("/api/nodes/4/screen");
      await user.click(choice("Browser"));
      expect(subject()).toBe(picked);
      expect(FakeSocket.history).toEqual([
        "+/api/nodes/4/screen",
        "-/api/nodes/4/screen",
        `+${path}`,
        `-${path}`,
        "+/api/nodes/4/screen",
        "-/api/nodes/4/screen",
        `+${path}`,
      ]);
    },
  );

  it.each<{
    lost: string;
    before: Partial<Engine>;
    pick: string;
    change: Partial<Engine>;
    offered: string;
    path: string;
  }>([
    {
      lost: "default browser for a node's",
      before: { defaultBrowser: true, nodes: [screenNode, browserNode] },
      pick: "Default browser",
      change: { defaultBrowser: false },
      offered: "Ada is not using the browseron Cloud",
      path: "/api/nodes/9/browser/1",
    },
    {
      lost: "node's browser for another node's",
      before: { nodes: [screenNode, browserNode, otherBrowserNode] },
      pick: "Cloud",
      change: { nodes: [screenNode, awayNode, otherBrowserNode] },
      offered: "Ada is not using the browseron Backup",
      path: "/api/nodes/12/browser/1",
    },
    {
      lost: "node's browser for the default one",
      before: { defaultBrowser: true, nodes: [screenNode, browserNode] },
      pick: "Cloud",
      change: { nodes: [screenNode, awayNode] },
      offered: "Ada is not using the browserOpen",
      path: "/api/browser/1",
    },
  ])(
    "does not trade a lost $lost by itself",
    async ({ before, pick, change, offered, path }) => {
      const user = userEvent.setup();
      const engine = fakeEngine(before);
      const { rerender } = render(panel(engine));
      await user.click(button("Screen"));
      await user.click(choice("Browser"));
      await user.click(choice(pick));
      await user.click(button("Open"));
      await user.click(choice("Computer"));
      await streaming("/api/nodes/4/screen");

      rerender(panel({ ...engine, ...change }));
      expect(subject()).toBe("Studio");
      const { length } = FakeSocket.instances;
      await user.click(choice("Browser"));
      expectOffer(offered);
      expect(FakeSocket.instances).toHaveLength(length);

      await user.click(button("Open"));
      expect(streams()).toEqual([path]);
    },
  );

  it("does not trade a default browser lost while it was shown", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({
      defaultBrowser: true,
      nodes: [screenNode, browserNode],
    });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(button("Open"));
    rerender(panel({ ...engine, defaultBrowser: false }));
    expect(popup()).toHaveTextContent("Waiting for Ada's default browser");

    await user.click(choice("Computer"));
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Browser"));
    expectOffer("Ada is not using the browseron Cloud");
    expect(FakeSocket.history).toEqual([
      "+/api/browser/1",
      "-/api/browser/1",
      "+/api/nodes/4/screen",
      "-/api/nodes/4/screen",
    ]);
  });

  it("goes straight to a node picked before the computer was shown", async () => {
    const user = userEvent.setup();
    render(
      panel(fakeEngine({ nodes: [screenNode, browserNode, otherBrowserNode] })),
    );
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(choice("Backup"));
    await user.click(choice("Computer"));
    await user.click(button("Open"));
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Browser"));
    expect(subject()).toBe("Ada · Backup");
    expect(streams()).toEqual(["/api/nodes/12/browser/1"]);
  });

  it("remembers the picked node after Close screen, and asks once it is lost", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({
      defaultBrowser: true,
      nodes: [screenNode, browserNode],
    });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(button("Open"));
    // Picked in the live view, not in the popup.
    await user.click(options());
    await user.click(choice("Cloud"));
    await user.click(button("Close screen"));

    await user.click(button("Screen"));
    await user.click(choice("Computer"));
    await user.click(button("Open"));
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Browser"));
    expect(subject()).toBe("Ada · Cloud");
    await user.click(choice("Computer"));
    await streaming("/api/nodes/4/screen");

    rerender(panel({ ...engine, nodes: [screenNode, awayNode] }));
    await user.click(choice("Browser"));
    expectOffer("Ada is not using the browserOpen");
  });

  it("does not trade a node picked but never shown for the default browser", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({
      defaultBrowser: true,
      nodes: [screenNode, browserNode],
    });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(choice("Cloud"));
    await user.click(choice("Computer"));
    await user.click(button("Open"));
    await streaming("/api/nodes/4/screen");

    rerender(panel({ ...engine, nodes: [screenNode, awayNode] }));
    await user.click(choice("Browser"));
    expectOffer("Ada is not using the browserOpen");
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("does not take the choice of a bot for one of a node", async () => {
    const user = userEvent.setup();
    render(
      panel(fakeEngine({ nodes: [screenNode, browserNode] }), CHAT, [1, 2]),
    );
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(choice("Ben"));
    await user.click(choice("Computer"));
    await user.click(button("Open"));
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Browser"));
    expectOffer("Ben is not using the browseron Cloud");
    expect(FakeSocket.instances).toHaveLength(1);
  });
});

function event(
  cursor: number,
  kind: string,
  fields: { text?: string; botId?: bigint; sessionId?: bigint } = {},
): ChatEvent {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    text: fields.text ?? "",
    botId: fields.botId ?? 1n,
    sessionId: fields.sessionId ?? CHAT,
  });
}

/** Bot `botId` acting on the screen of `nodeId` in the turn begun at `turn`. */
const uses = (cursor: number, turn: number, nodeId: number, botId = 1n) =>
  event(cursor, "ai_screen", {
    text: `${String(turn)}:${String(nodeId)}`,
    botId,
  });

/** As `uses`, but in the browser the bot has on `nodeId`. */
const browses = (cursor: number, turn: number, nodeId: number, botId = 1n) =>
  event(cursor, "ai_screen", {
    text: `${String(turn)}:${String(nodeId)}:browser`,
    botId,
  });

/** As `browses`, but in the default browser, which is on no node. */
const browsesDefault = (cursor: number, turn: number, botId = 1n) =>
  event(cursor, "ai_screen", { text: `${String(turn)}:browser`, botId });

/** `engine` with a turn of bot 1 begun at `turn`, then `events`. */
function working(
  engine: Engine,
  turn: number,
  ...events: readonly ChatEvent[]
): Engine {
  return {
    ...engine,
    events: [...engine.events, event(turn, "ai_started"), ...events],
  };
}

/** How long a screen that opened by itself outlives the turns that used it. */
const LINGER = 30_000;

/** `engine` after `events` arrived. */
const after = (engine: Engine, ...events: readonly ChatEvent[]): Engine => ({
  ...engine,
  events: [...engine.events, ...events],
});

describe("a bot acting on a screen", () => {
  const nodes = [screenNode, otherNode];

  /** A chat with a turn begun at 10, before any screen action. */
  function start(
    overrides: Partial<Engine> = {},
    members: readonly number[] = [],
  ) {
    let engine = working(fakeEngine({ nodes, ...overrides }), 10);
    const { rerender, unmount } = render(panel(engine, CHAT, members));
    return {
      unmount,
      /** Delivers `events`, with any other change of the engine. */
      receive: (events: readonly ChatEvent[], change: Partial<Engine> = {}) => {
        engine = { ...after(engine, ...events), ...change };
        rerender(panel(engine, CHAT, members));
      },
      current: () => engine,
    };
  }

  const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("opens its node view-only and leaves the focus where it is", async () => {
    const field = document.createElement("div");
    field.tabIndex = 0;
    document.body.append(field);
    field.focus();
    const { receive } = start();
    expect(viewed()).toBeNull();

    receive([uses(11, 10, 6)]);
    expect(viewed()).toBe("Screen of Laptop");
    expect(trigger()).toEqual({ pinned: false, open: true });
    expect(controls()).toEqual([]);
    await wait(0);
    expect(field).toHaveFocus();

    receive([uses(12, 10, 6), event(13, "assistant")]);
    await wait(LINGER);
    expect(viewed()).toBeNull();
    expect(field).toHaveFocus();
    field.remove();
  });

  it("does not open for the log held at mount or the backlog of a reconnect", () => {
    const engine = working(fakeEngine({ nodes }), 10, uses(11, 10, 4));
    const { rerender } = render(panel(engine));
    expect(viewed()).toBeNull();

    rerender(panel({ ...engine, status: "offline" }));
    const back = after(engine, uses(12, 10, 4));
    rerender(panel(back));
    expect(viewed()).toBeNull();

    // The turn is still the same one: its next action opens the screen.
    rerender(panel(after(back, uses(13, 10, 4))));
    expect(viewed()).toBe("Screen of Studio");
  });

  it("does not open for a chat mounted before the engine was online", () => {
    const { receive } = start({ status: "connecting" });
    receive([uses(11, 10, 4)], { status: "online" });
    expect(viewed()).toBeNull();
    receive([uses(12, 10, 4)]);
    expect(viewed()).toBe("Screen of Studio");
  });

  it.each([
    {
      name: "while the page is hidden",
      leave: () => {
        vi.spyOn(document, "hasFocus").mockReturnValue(false);
        vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
      },
      back: () => {
        vi.spyOn(document, "hasFocus").mockReturnValue(true);
        vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
      },
    },
    {
      name: "while the window is not focused",
      leave: () => {
        vi.spyOn(document, "hasFocus").mockReturnValue(false);
      },
      back: () => {
        vi.spyOn(document, "hasFocus").mockReturnValue(true);
      },
    },
    {
      name: "behind a dialog",
      leave: () => {
        const scrim = document.createElement("div");
        scrim.dataset["slot"] = "dialog-overlay";
        document.body.append(scrim);
      },
      back: () => {
        document.querySelector('[data-slot="dialog-overlay"]')?.remove();
      },
    },
  ])("neither opens $name nor catches up later", ({ leave, back }) => {
    const { receive } = start();
    leave();
    receive([uses(11, 10, 4)]);
    expect(viewed()).toBeNull();

    back();
    fireEvent(document, new Event("visibilitychange"));
    fireEvent.focus(window);
    receive([]);
    expect(viewed()).toBeNull();

    receive([uses(12, 10, 4)]);
    expect(viewed()).toBe("Screen of Studio");
  });

  it("opens for nothing but a screen action of an open turn of this chat", () => {
    const { receive } = start({
      nodes: [...nodes, { id: 8, scopes: 3, online: true }],
    });
    receive([
      event(11, "ai_tool", { text: "/run ls" }),
      event(12, "approval_requested", { text: "/computer 4 {}" }),
      event(13, "ai_screen", { text: "10:4", sessionId: 2n }),
      event(14, "ai_screen", { text: "node 4" }),
      // Not a turn of that bot, then a node that shares no screen.
      uses(15, 10, 4, 2n),
      uses(16, 10, 8),
      event(17, "ai_cancelled"),
      // Logged late, after its turn ended.
      uses(18, 10, 4),
    ]);
    expect(viewed()).toBeNull();
  });

  it("stays closed for the turn it was closed in, even after leaving the chat", () => {
    const { receive, unmount, current } = start();
    receive([uses(11, 10, 4)]);
    fireEvent.click(button("Close screen"));
    expect(viewed()).toBeNull();
    receive([uses(12, 10, 4)]);
    expect(viewed()).toBeNull();

    unmount();
    const { rerender } = render(panel(current()));
    const again = after(current(), uses(13, 10, 4));
    rerender(panel(again));
    expect(viewed()).toBeNull();

    const next = working(after(again, event(14, "assistant")), 15);
    rerender(panel(after(next, uses(16, 15, 4))));
    expect(viewed()).toBe("Screen of Studio");
  });

  it("closes 30 seconds after the last turn that used it, not another one's", async () => {
    const { receive } = start();
    receive([event(11, "ai_started", { botId: 2n })]);
    receive([event(12, "ai_started", { botId: 3n })]);
    receive([uses(13, 10, 4), uses(14, 11, 4, 2n)]);
    receive([event(15, "assistant"), event(16, "ai_failed", { botId: 3n })]);
    await wait(LINGER * 2);
    expect(viewed()).toBe("Screen of Studio");

    receive([event(17, "ai_cancelled", { botId: 2n })]);
    await wait(LINGER - 1);
    expect(viewed()).toBe("Screen of Studio");
    await wait(1);
    expect(viewed()).toBeNull();
    expect(popup()).not.toBeInTheDocument();
  });

  it("stays when the next turn goes on with the same screen in time", async () => {
    const { receive } = start();
    receive([uses(11, 10, 4)]);
    const region = screen.getByRole("region", { name: "Screen of Studio" });
    receive([event(12, "assistant")]);
    await wait(LINGER - 1);
    receive([event(13, "ai_started"), uses(14, 13, 4)]);
    await wait(LINGER * 2);
    expect(region).toBeInTheDocument();

    // The time starts over with the end of that turn.
    receive([event(15, "assistant")]);
    await wait(LINGER - 1);
    expect(region).toBeInTheDocument();
    await wait(1);
    expect(viewed()).toBeNull();
  });

  it("starts the time over for a turn that used it and ended at once", async () => {
    const { receive } = start();
    receive([uses(11, 10, 4), event(12, "assistant")]);
    await wait(LINGER - 1000);
    // Start, use, and end arrive together, so no render sees it running.
    receive([event(13, "ai_started"), uses(14, 13, 4), event(15, "assistant")]);
    await wait(LINGER - 1);
    expect(viewed()).toBe("Screen of Studio");
    await wait(1);
    expect(viewed()).toBeNull();
  });

  it("does not outstay its time for a turn that never used it", async () => {
    const { receive } = start();
    receive([uses(11, 10, 4), event(12, "assistant")]);
    await wait(LINGER - 1000);
    receive([event(13, "ai_started"), event(14, "assistant")]);
    await wait(1000);
    expect(viewed()).toBeNull();
  });

  it("closes after a turn whose end was missed while offline", async () => {
    const { receive } = start();
    receive([uses(11, 10, 4)]);
    receive([], { status: "offline" });
    expect(popup()).toHaveTextContent("Waiting for Studio");
    receive([event(12, "assistant")], { status: "online" });
    expect(viewed()).toBe("Screen of Studio");
    await wait(LINGER);
    expect(viewed()).toBeNull();
  });

  it.each([
    { claim: "Pin screen", release: "Pin screen" },
    { claim: "Expand screen", release: "Minimize screen" },
  ])("keeps the screen after $claim", async ({ claim, release }) => {
    const { receive } = start();
    receive([uses(11, 10, 4)]);
    fireEvent.click(choice(claim));
    // Nor does it move to another node.
    receive([uses(12, 10, 6), event(13, "assistant")]);
    await wait(LINGER * 2);
    expect(viewed()).toBe("Screen of Studio");

    // Releasing it hides nothing yet; the time starts there.
    fireEvent.click(choice(release));
    expect(viewed()).toBe("Screen of Studio");
    await wait(LINGER - 1);
    expect(viewed()).toBe("Screen of Studio");
    await wait(1);
    expect(viewed()).toBeNull();
  });

  it("follows the turn to another node unless another bot still uses this one", () => {
    const { receive } = start();
    receive([event(11, "ai_started", { botId: 2n })]);
    receive([uses(12, 10, 4)]);
    receive([uses(13, 10, 6)]);
    expect(viewed()).toBe("Screen of Laptop");

    receive([uses(14, 11, 4, 2n)]);
    expect(viewed()).toBe("Screen of Laptop");
    receive([event(15, "assistant")]);
    receive([uses(16, 11, 4, 2n)]);
    expect(viewed()).toBe("Screen of Studio");
  });

  it("leaves a screen or popup the user opened alone", async () => {
    const { receive } = start();
    fireEvent.click(button("Screen"));
    receive([uses(11, 10, 6)]);
    expect(viewed()).toBeNull();
    fireEvent.click(button("Open"));
    expect(viewed()).toBe("Screen of Studio");

    receive([uses(12, 10, 6), event(13, "assistant")]);
    await wait(LINGER * 2);
    expect(viewed()).toBe("Screen of Studio");
  });

  it("stays on standby after Stop preview, whatever the bot does", async () => {
    const { receive } = start({ nodes: [...nodes, browserNode] });
    receive([uses(11, 10, 4)]);
    await streaming("/api/nodes/4/screen");
    fireEvent.click(choice("Stop preview"));
    receive([uses(12, 10, 4), uses(13, 10, 6), browses(14, 10, 9)]);
    receive([event(15, "assistant"), event(16, "ai_started")]);
    receive([uses(17, 16, 6)]);
    await wait(LINGER * 2);
    expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
    expect(trigger()).toEqual({ pinned: true, open: true });
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/4/screen",
      "-/api/nodes/4/screen",
    ]);

    fireEvent.click(button("Open"));
    await streaming("/api/nodes/4/screen");
    expect(viewed()).toBe("Screen of Studio");
  });

  it("does not open again in the turn it was stopped in once standby is closed", () => {
    const { receive } = start();
    receive([uses(11, 10, 4)]);
    fireEvent.click(choice("Stop preview"));
    fireEvent.click(button("Close screen"));
    expect(trigger()).toEqual(CLOSED);
    receive([uses(12, 10, 4)]);
    expect(trigger()).toEqual(CLOSED);

    receive([event(13, "assistant"), event(14, "ai_started")]);
    receive([uses(15, 14, 4)]);
    expect(viewed()).toBe("Screen of Studio");
  });

  it("stays with a node chosen by hand", () => {
    const { receive } = start();
    receive([uses(11, 10, 4)]);
    fireEvent.click(choice("Laptop"));
    expect(viewed()).toBe("Screen of Laptop");
    expect(trigger()).toEqual({ pinned: true, open: true });
    receive([uses(12, 10, 4)]);
    expect(viewed()).toBe("Screen of Laptop");
  });

  it("stays under the hands of a user who took over, unpinned, until it is small again", async () => {
    const { receive } = start();
    receive([uses(11, 10, 4)]);
    await streaming("/api/nodes/4/screen");
    accept();
    const rfb = lastRfb();
    act(() => {
      rfb.emit("connect", {});
    });
    fireEvent.click(button("Expand screen"));
    fireEvent.click(button("Take over"));
    expect(trigger()).toEqual({ pinned: false, open: true });
    receive([uses(12, 10, 6), event(13, "assistant")]);
    await wait(LINGER * 2);
    expect(viewed()).toBe("Screen of Studio");
    expect(rfb.viewOnly).toBe(false);

    fireEvent.click(button("Minimize screen"));
    expect(sealed(rfb)).toBe(true);
    expect(trigger()).toEqual({ pinned: false, open: true });
    await wait(LINGER - 1);
    expect(viewed()).toBe("Screen of Studio");
    await wait(1);
    expect(viewed()).toBeNull();
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/4/screen",
      "-/api/nodes/4/screen",
    ]);
  });

  it("offers the node in use first", () => {
    const { receive } = start();
    receive([uses(11, 10, 6)]);
    fireEvent.click(button("Close screen"));
    expect(viewed()).toBeNull();
    fireEvent.click(button("Screen"));
    expect(popup()).toHaveTextContent("Ada is using Laptop now");
  });

  it("frees the node's stream while the page is hidden unless it is pinned", async () => {
    const visibility = vi.spyOn(document, "visibilityState", "get");
    const show = (state: DocumentVisibilityState) => {
      visibility.mockReturnValue(state);
      fireEvent(document, new Event("visibilitychange"));
    };
    const { receive } = start();
    receive([uses(11, 10, 4)]);
    await act(() =>
      vi.waitFor(() => {
        expect(FakeSocket.instances).toHaveLength(1);
      }),
    );
    show("hidden");
    expect(viewed()).toBeNull();
    expect(lastSocket().closed).toBe(true);
    show("visible");
    expect(viewed()).toBeNull();

    // Hiding the page did not dismiss the turn.
    receive([uses(12, 10, 4)]);
    expect(viewed()).toBe("Screen of Studio");
    fireEvent.click(choice("Pin screen"));
    show("hidden");
    expect(viewed()).toBe("Screen of Studio");
  });

  it("closes with its chat", () => {
    const { receive, unmount } = start();
    receive([uses(11, 10, 4)]);
    unmount();
    expect(viewed()).toBeNull();
  });

  describe("pinned from the header", () => {
    it("keeps the view as it is with Pin screen, on the same connection", async () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      await streaming("/api/nodes/4/screen");
      fireEvent.click(choice("Pin screen"));
      expect(trigger()).toEqual({ pinned: true, open: true });
      expect(choice("Pin screen")).toHaveAttribute("aria-pressed", "true");

      receive([event(12, "assistant")]);
      await wait(LINGER * 2);
      expect(viewed()).toBe("Screen of Studio");
      fireEvent.click(choice("Pin screen"));
      expect(trigger()).toEqual({ pinned: false, open: true });
      expect(choice("Pin screen")).toHaveAttribute("aria-pressed", "false");
      expect(FakeSocket.history).toEqual(["+/api/nodes/4/screen"]);
    });

    it("comes forward on each press of Screen, and goes small again, on the same connection", async () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      await streaming("/api/nodes/4/screen");
      fireEvent.click(button("Screen"));
      expect(button("Minimize screen")).toBeInTheDocument();
      expect(trigger()).toEqual({ pinned: true, open: true });
      fireEvent.click(button("Screen"));
      expect(button("Expand screen")).toBeInTheDocument();

      // Pinned and small, a press opens it once more instead of letting go.
      fireEvent.click(button("Screen"));
      expect(button("Minimize screen")).toBeInTheDocument();
      receive([event(12, "assistant")]);
      await wait(LINGER * 2);
      expect(viewed()).toBe("Screen of Studio");
      expect(FakeSocket.history).toEqual(["+/api/nodes/4/screen"]);
    });

    it("comes forward when the screen it shows is asked for, not another", () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      act(() => {
        raiseScreen(CHAT, { nodeId: 6, botId: null });
        raiseScreen(99n, { nodeId: 4, botId: null });
      });
      expect(button("Expand screen")).toBeInTheDocument();
      act(() => {
        raiseScreen(CHAT, { nodeId: 4, botId: null });
      });
      expect(button("Minimize screen")).toBeInTheDocument();
      expect(trigger()).toEqual({ pinned: true, open: true });
    });

    it("goes back to following the bot when unpinned during its turn", async () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Pin screen"));
      fireEvent.click(choice("Pin screen"));
      await wait(LINGER * 2);
      expect(viewed()).toBe("Screen of Studio");

      receive([uses(12, 10, 6)]);
      expect(viewed()).toBe("Screen of Laptop");
      receive([event(13, "assistant")]);
      await wait(LINGER - 1);
      expect(viewed()).toBe("Screen of Laptop");
      await wait(1);
      expect(viewed()).toBeNull();
    });

    it("closes a preview the user opened 30 seconds after it was unpinned", async () => {
      start();
      fireEvent.click(button("Screen"));
      fireEvent.click(button("Open"));
      expect(trigger()).toEqual({ pinned: true, open: true });
      await wait(LINGER * 2);
      fireEvent.click(choice("Pin screen"));
      await wait(LINGER - 1);
      expect(viewed()).toBe("Screen of Studio");

      // Pinned again in time, it stays, and the time starts over after that.
      fireEvent.click(choice("Pin screen"));
      await wait(LINGER * 2);
      expect(viewed()).toBe("Screen of Studio");
      fireEvent.click(choice("Pin screen"));
      await wait(LINGER - 1);
      expect(viewed()).toBe("Screen of Studio");
      await wait(1);
      expect(viewed()).toBeNull();
      expect(trigger()).toEqual(CLOSED);
    });

    it("keeps the large view when unpinned until it is made small", async () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Pin screen"));
      fireEvent.click(button("Expand screen"));
      receive([event(12, "assistant")]);
      fireEvent.click(choice("Pin screen"));
      await wait(LINGER * 2);
      expect(viewed()).toBe("Screen of Studio");
      fireEvent.click(button("Minimize screen"));
      await wait(LINGER - 1);
      expect(viewed()).toBe("Screen of Studio");
      await wait(1);
      expect(viewed()).toBeNull();
    });

    it("leads from a screen it waits for to another", () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      receive([], { nodes: [{ ...screenNode, online: false }, otherNode] });
      expect(viewed()).toBeNull();
      fireEvent.click(button("Screen"));
      expect(popup()).toHaveTextContent("Laptop");
      fireEvent.click(button("Open"));
      expect(viewed()).toBe("Screen of Laptop");
    });

    it("is unpinned by Close screen, and so is the next one", () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      fireEvent.click(button("Screen"));
      fireEvent.click(button("Close screen"));
      expect(trigger()).toEqual(CLOSED);
      receive([uses(12, 10, 4)]);
      expect(viewed()).toBeNull();
      receive([event(13, "assistant"), event(14, "ai_started")]);
      receive([uses(15, 14, 4)]);
      expect(viewed()).toBe("Screen of Studio");
      expect(trigger()).toEqual({ pinned: false, open: true });
    });

    it("lets a bot open the screen, unpinned, once its popup was closed", () => {
      const { receive } = start();
      fireEvent.click(button("Screen"));
      receive([uses(11, 10, 4)]);
      expect(viewed()).toBeNull();
      fireEvent.click(button("Close screen"));
      receive([uses(12, 10, 4)]);
      expect(viewed()).toBe("Screen of Studio");
      expect(trigger()).toEqual({ pinned: false, open: true });
    });

    it("frees an unpinned preview while the page is hidden, for the turn to open again", () => {
      const visibility = vi.spyOn(document, "visibilityState", "get");
      const { receive } = start();
      fireEvent.click(button("Screen"));
      fireEvent.click(button("Open"));
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Pin screen"));
      visibility.mockReturnValue("hidden");
      fireEvent(document, new Event("visibilitychange"));
      expect(trigger()).toEqual(CLOSED);
      visibility.mockReturnValue("visible");
      fireEvent(document, new Event("visibilitychange"));
      receive([uses(12, 10, 4)]);
      expect(viewed()).toBe("Screen of Studio");
    });
  });

  describe("or in its browser", () => {
    const mixed = [screenNode, browserNode];

    it("opens that bot's browser view-only and leaves the focus where it is", () => {
      const field = document.createElement("div");
      field.tabIndex = 0;
      document.body.append(field);
      field.focus();
      const { receive } = start({ nodes: mixed });
      receive([browses(11, 10, 9)]);
      expect(subject()).toBe("Ada · Cloud");
      expect(trigger()).toEqual({ pinned: false, open: true });
      expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
      expect(controls()).toEqual([]);
      expect(field).toHaveFocus();
      field.remove();
    });

    it("stays with the browser a user took over", () => {
      const { receive } = start({ nodes: mixed });
      receive([browses(11, 10, 9)]);
      const socket = accept();
      fireEvent.click(button("Expand screen"));
      fireEvent.click(button("Take control"));
      expect(socket.sent.at(-1)).toBe('{"type":"take"}');
      receive([uses(12, 10, 4)]);
      act(() => {
        socket.answer({ type: "ok" });
      });
      expect(button("Return control to Ada")).toBeInTheDocument();
      receive([uses(13, 10, 4)]);
      expect(subject()).toBe("Ada · Cloud");
      expect(trigger()).toEqual({ pinned: false, open: true });
      expect(FakeSocket.history).toEqual(["+/api/nodes/9/browser/1"]);

      // Taking control pinned nothing: small, it follows the bot again.
      fireEvent.click(button("Minimize screen"));
      expect(controls()).toEqual([]);
      receive([uses(14, 10, 4)]);
      expect(subject()).toBe("Studio");
    });

    it("moves between the computer and the browser with the latest action", async () => {
      const { receive } = start({ nodes: mixed });
      receive([uses(11, 10, 4)]);
      await streaming("/api/nodes/4/screen");
      receive([browses(12, 10, 9)]);
      expect(subject()).toBe("Ada · Cloud");
      expect(source()).toBe("Browser");
      receive([uses(13, 10, 4)]);
      await streaming("/api/nodes/4/screen");
      expect(source()).toBe("Computer");
      // Of several that arrive together, the last one counts.
      receive([browses(14, 10, 9), uses(15, 10, 4), browses(16, 10, 9)]);
      expect(subject()).toBe("Ada · Cloud");
      expect(FakeSocket.history).toEqual([
        "+/api/nodes/4/screen",
        "-/api/nodes/4/screen",
        "+/api/nodes/9/browser/1",
        "-/api/nodes/9/browser/1",
        "+/api/nodes/4/screen",
        "-/api/nodes/4/screen",
        "+/api/nodes/9/browser/1",
      ]);
    });

    it("tells a node's screen from a browser on the same node", async () => {
      const { receive } = start({ nodes: [bothNode] }, [1, 2]);
      receive([event(11, "ai_started", { botId: 2n })]);
      receive([uses(12, 10, 5)]);
      expect(subject()).toBe("Den");
      receive([browses(13, 10, 5)]);
      expect(subject()).toBe("Ada · Den");

      // Ben at work on the screen keeps Ada's browser no longer open.
      receive([uses(14, 11, 5, 2n), event(15, "assistant")]);
      await wait(LINGER - 1);
      expect(subject()).toBe("Ada · Den");
      await wait(1);
      expect(subject()).toBeNull();
      expect(streams()).toEqual([]);
    });

    it("tells the browsers of two bots on one node apart", () => {
      const { receive } = start({ nodes: mixed }, [1, 2]);
      receive([event(11, "ai_started", { botId: 2n })]);
      receive([browses(12, 10, 9)]);
      receive([browses(13, 11, 9, 2n)]);
      expect(subject()).toBe("Ada · Cloud");
      receive([event(14, "assistant")]);
      receive([browses(15, 11, 9, 2n)]);
      expect(subject()).toBe("Ben · Cloud");
      expect(FakeSocket.history).toEqual([
        "+/api/nodes/9/browser/1",
        "-/api/nodes/9/browser/1",
        "+/api/nodes/9/browser/2",
      ]);
    });

    it("opens for no other bot, chat, node, or text", () => {
      const { receive } = start({ nodes: mixed }, [1, 2]);
      receive([
        event(11, "ai_started", { botId: 3n }),
        // Cleo is not in this chat.
        browses(12, 11, 9, 3n),
        // Another chat, then nodes that do not offer what was used.
        event(13, "ai_screen", { text: "10:9:browser", sessionId: 2n }),
        browses(14, 10, 4),
        uses(15, 10, 9),
        event(16, "ai_screen", { text: "10:9:desktop" }),
        event(17, "ai_screen", { text: "10:9:browser:1" }),
      ]);
      expect(subject()).toBeNull();
      expect(FakeSocket.instances).toHaveLength(0);
    });

    it("opens for a guest that answers here, and offers it with the chat's bot", async () => {
      const engine = working(fakeEngine({ nodes: mixed }), 10);
      const shown = (next: Engine, guests: readonly number[]) => (
        <ScreenPanel
          engine={next}
          sessionId={CHAT}
          bot={ada}
          members={[]}
          guests={guests}
        />
      );
      const { rerender } = render(shown(engine, []));
      // Its turn and its first page may arrive at once.
      const visited = after(
        engine,
        event(11, "ai_started", { botId: 2n }),
        browses(12, 11, 9, 2n),
      );
      rerender(shown(visited, [2]));
      expect(subject()).toBe("Ben · Cloud");
      expect(streams()).toEqual(["/api/nodes/9/browser/2"]);

      rerender(
        shown(after(visited, event(13, "assistant", { botId: 2n })), [2]),
      );
      await wait(LINGER);
      expect(subject()).toBeNull();
      fireEvent.click(button("Screen"));
      fireEvent.click(choice("Browser"));
      fireEvent.click(options());
      // Never Cleo, who has not answered here.
      expect(choicesOf("Bot").map(([name]) => name)).toEqual(["Ada", "Ben"]);
    });

    it("opens on a node only for a bot that may use it", () => {
      const { receive } = start(
        { nodes: [screenNode, { ...browserNode, bot_ids: [2] }] },
        [1, 2],
      );
      receive([browses(11, 10, 9)]);
      expect(subject()).toBeNull();
      expect(FakeSocket.instances).toHaveLength(0);
      receive([event(12, "ai_started", { botId: 2n }), browses(13, 12, 9, 2n)]);
      expect(subject()).toBe("Ben · Cloud");
    });

    it.each([
      {
        latest: "Ada's computer",
        events: [browses(12, 11, 9, 2n), uses(13, 10, 4)],
        first: "Computer",
        offered: "Ada is using Studio now",
      },
      {
        latest: "Ada's browser",
        events: [uses(12, 11, 4, 2n), browses(13, 10, 9)],
        first: "Browser",
        offered: "Ada is using the browser nowon Cloud",
      },
      {
        latest: "Ben's browser",
        events: [uses(12, 10, 4), browses(13, 11, 9, 2n)],
        first: "Browser",
        offered: "Ben is using the browser nowon Cloud",
      },
      {
        latest: "work in another chat",
        events: [
          uses(12, 10, 4),
          event(13, "ai_started", { sessionId: 2n }),
          event(14, "ai_screen", { text: "13:9:browser", sessionId: 2n }),
        ],
        first: "Computer",
        offered: "Ada is using Studio now",
      },
      {
        latest: "a turn that ended",
        events: [browses(12, 10, 9), event(13, "assistant")],
        first: "Computer",
        offered: "The screen of Studio can be viewed",
      },
    ])(
      "opens nothing for a replayed log and offers the latest in use: $latest",
      ({ events, first, offered }) => {
        const engine = working(
          fakeEngine({ nodes: mixed }),
          10,
          event(11, "ai_started", { botId: 2n }),
          ...events,
        );
        render(panel(engine, CHAT, [1, 2]));
        expect(subject()).toBeNull();

        fireEvent.click(button("Screen"));
        expect(source()).toBe(first);
        expect(popup()).toHaveTextContent(offered);
        expect(FakeSocket.instances).toHaveLength(0);
      },
    );

    it.each(["Pin screen", "Expand screen"])(
      "leaves a computer kept with %s alone",
      async (claim) => {
        const { receive } = start({ nodes: mixed });
        receive([uses(11, 10, 4)]);
        fireEvent.click(choice(claim));
        receive([browses(12, 10, 9)]);
        expect(subject()).toBe("Studio");
        await streaming("/api/nodes/4/screen");
        expect(FakeSocket.instances).toHaveLength(1);
      },
    );

    it("leaves the popup and the source chosen in it alone", () => {
      const { receive } = start({ nodes: mixed });
      fireEvent.click(button("Screen"));
      receive([browses(11, 10, 9)]);
      expect(source()).toBe("Computer");
      expect(popup()).toHaveTextContent("The screen of Studio can be viewed");
      expect(FakeSocket.instances).toHaveLength(0);
    });

    it("is what a switch by hand shows, but only during that turn", async () => {
      const { receive } = start({ nodes: mixed });
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Pin screen"));
      receive([browses(12, 10, 9)]);
      expect(subject()).toBe("Studio");
      fireEvent.click(choice("Browser"));
      expect(subject()).toBe("Ada · Cloud");
      expect(streams()).toEqual(["/api/nodes/9/browser/1"]);

      fireEvent.click(choice("Computer"));
      await streaming("/api/nodes/4/screen");
      receive([event(13, "assistant")]);
      fireEvent.click(choice("Browser"));
      expect(subject()).toBeNull();
      expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
      expect(streams()).toEqual([]);
    });

    it("is not taken for the user's choice once the popup offered it", async () => {
      const { receive } = start({ nodes: mixed });
      receive([browses(11, 10, 9)]);
      fireEvent.click(button("Close screen"));
      fireEvent.click(button("Screen"));
      expect(popup()).toHaveTextContent("Ada is using the browser nowon Cloud");
      receive([event(12, "assistant")]);
      fireEvent.click(choice("Computer"));
      fireEvent.click(button("Open"));
      await streaming("/api/nodes/4/screen");

      fireEvent.click(choice("Browser"));
      expect(subject()).toBeNull();
      expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
      expect(streams()).toEqual([]);
    });

    it("pins a source chosen by hand and follows the bot again once unpinned", async () => {
      const { receive } = start({ defaultBrowser: true, nodes: mixed });
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Browser"));
      expect(subject()).toBe("Ada · Default browser");
      expect(trigger()).toEqual({ pinned: true, open: true });
      receive([uses(12, 10, 4)]);
      await wait(LINGER * 2);
      expect(subject()).toBe("Ada · Default browser");

      // Unpinning alone neither moves it nor connects again.
      const { length } = FakeSocket.instances;
      fireEvent.click(choice("Pin screen"));
      expect(subject()).toBe("Ada · Default browser");
      expect(FakeSocket.instances).toHaveLength(length);
      receive([uses(13, 10, 4)]);
      expect(subject()).toBe("Studio");
    });

    it("stays closed for the whole turn it was closed in, but not for another bot's", () => {
      const { receive } = start({ nodes: mixed }, [1, 2]);
      receive([event(11, "ai_started", { botId: 2n })]);
      receive([browses(12, 10, 9), browses(13, 11, 9, 2n)]);
      expect(subject()).toBe("Ada · Cloud");
      fireEvent.click(button("Close screen"));
      receive([browses(14, 10, 9), uses(15, 10, 4)]);
      expect(subject()).toBeNull();
      receive([browses(16, 11, 9, 2n)]);
      expect(subject()).toBe("Ben · Cloud");
    });

    it("stays closed for that turn when the switch away went through the popup", () => {
      const { receive } = start({ nodes: mixed });
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Browser"));
      expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
      fireEvent.click(button("Open"));
      expect(subject()).toBe("Ada · Cloud");
      fireEvent.click(button("Close screen"));
      receive([uses(12, 10, 4)]);
      expect(subject()).toBeNull();

      receive([event(13, "assistant"), event(14, "ai_started")]);
      receive([uses(15, 14, 4)]);
      expect(subject()).toBe("Studio");
    });

    it("opens again in that turn when the popup was closed without a preview", () => {
      const { receive } = start({ nodes: mixed });
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Browser"));
      fireEvent.click(button("Close screen"));
      expect(popup()).not.toBeInTheDocument();
      receive([uses(12, 10, 4)]);
      expect(subject()).toBe("Studio");
    });

    it("stays closed when closed after a switch away from the bot's work", () => {
      const { receive } = start({ defaultBrowser: true, nodes: mixed });
      receive([uses(11, 10, 4)]);
      fireEvent.click(choice("Browser"));
      expect(subject()).toBe("Ada · Default browser");
      fireEvent.click(button("Close screen"));
      receive([uses(12, 10, 4)]);
      expect(subject()).toBeNull();
    });

    describe("which is the default one", () => {
      const onDefault = { defaultBrowser: true, nodes: mixed };

      it("opens it view-only without any node and closes 30 seconds after the turn", async () => {
        const { receive } = start({ defaultBrowser: true, nodes: [] });
        receive([browsesDefault(11, 10)]);
        expect(subject()).toBe("Ada · Default browser");
        expect(trigger()).toEqual({ pinned: false, open: true });
        expect(streams()).toEqual(["/api/browser/1"]);
        expect(controls()).toEqual([]);

        receive([event(12, "assistant")]);
        await wait(LINGER - 1);
        expect(subject()).toBe("Ada · Default browser");
        await wait(1);
        expect(subject()).toBeNull();
        expect(streams()).toEqual([]);
      });

      it("moves between it and a node's browser with the latest action", () => {
        const { receive } = start(onDefault);
        receive([browsesDefault(11, 10)]);
        receive([browses(12, 10, 9)]);
        expect(subject()).toBe("Ada · Cloud");
        receive([browsesDefault(13, 10)]);
        expect(subject()).toBe("Ada · Default browser");
        expect(FakeSocket.history).toEqual([
          "+/api/browser/1",
          "-/api/browser/1",
          "+/api/nodes/9/browser/1",
          "-/api/nodes/9/browser/1",
          "+/api/browser/1",
        ]);
      });

      it("pins a place chosen by hand and follows the bot again once unpinned", () => {
        const { receive } = start(onDefault);
        receive([browsesDefault(11, 10)]);
        fireEvent.click(options());
        fireEvent.click(choice("Cloud"));
        expect(trigger()).toEqual({ pinned: true, open: true });
        receive([browsesDefault(12, 10)]);
        expect(subject()).toBe("Ada · Cloud");

        fireEvent.click(choice("Pin screen"));
        expect(subject()).toBe("Ada · Cloud");
        receive([browsesDefault(13, 10)]);
        expect(subject()).toBe("Ada · Default browser");
      });

      it("keeps it while pinned", async () => {
        const { receive } = start(onDefault);
        receive([browsesDefault(11, 10)]);
        const socket = accept();
        fireEvent.click(choice("Pin screen"));
        receive([browses(12, 10, 9), event(13, "assistant")]);
        // An engine that is there, so the connection itself does not end.
        for (let time = 0; time < LINGER * 2; time += 10_000) {
          act(() => {
            socket.answer({ type: "alive" });
          });
          await wait(10_000);
        }
        expect(subject()).toBe("Ada · Default browser");
        expect(FakeSocket.history).toEqual(["+/api/browser/1"]);
      });

      it("tells two bots in it apart", () => {
        const { receive } = start(onDefault, [1, 2]);
        receive([event(11, "ai_started", { botId: 2n })]);
        receive([browsesDefault(12, 10)]);
        receive([browsesDefault(13, 11, 2n)]);
        expect(subject()).toBe("Ada · Default browser");
        receive([event(14, "assistant")]);
        receive([browsesDefault(15, 11, 2n)]);
        expect(subject()).toBe("Ben · Default browser");
        expect(streams()).toEqual(["/api/browser/2"]);
      });

      it("opens nothing for a replayed log and offers the latest in use", () => {
        const engine = working(
          fakeEngine(onDefault),
          10,
          browsesDefault(11, 10),
          browses(12, 10, 9),
          browsesDefault(13, 10),
        );
        render(panel(engine));
        expect(subject()).toBeNull();
        fireEvent.click(button("Screen"));
        expect(source()).toBe("Browser");
        expect(popup()).toHaveTextContent("Ada is using the browser now");
        expect(FakeSocket.instances).toHaveLength(0);
      });

      it("opens a node's browser for it no more than it for a node's", () => {
        const { receive } = start({ nodes: mixed });
        receive([browsesDefault(11, 10)]);
        expect(subject()).toBeNull();
        // The engine offers it now, but not the browser of node 9.
        receive([browses(12, 10, 9)], {
          defaultBrowser: true,
          nodes: [screenNode],
        });
        expect(subject()).toBeNull();
        expect(FakeSocket.instances).toHaveLength(0);
      });

      it("opens for no malformed text", () => {
        const { receive } = start(onDefault);
        receive(
          ["10:0:browser", "10::browser", "10:browser:9", "browser"].map(
            (text, index) => event(11 + index, "ai_screen", { text }),
          ),
        );
        expect(subject()).toBeNull();
        expect(FakeSocket.instances).toHaveLength(0);
      });
    });

    describe("until nobody uses it any more", () => {
      const INACTIVE =
        "The browser is inactive after 10 minutes without activity.";

      /** Has the engine end the view on `socket` for want of use. */
      const expire = (socket: FakeSocket) => {
        act(() => {
          socket.answer({ type: "error", code: "idle" });
        });
        expect(socket.closed).toBe(true);
      };
      const hideAndShow = () => {
        for (const state of ["hidden", "visible"] as const) {
          vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
          fireEvent(document, new Event("visibilitychange"));
        }
      };

      it.each([false, true])(
        "closes the small view, pinned: %s, until the bot goes on",
        async (pinned) => {
          const { receive } = start({ defaultBrowser: true });
          receive([browsesDefault(11, 10)]);
          const socket = accept();
          if (pinned) {
            fireEvent.click(choice("Pin screen"));
            expect(window.location.pathname).toContain("browser");
          }
          expire(socket);
          expect(trigger()).toEqual(CLOSED);
          expect(window.location.pathname).not.toContain("browser");
          hideAndShow();
          await wait(LINGER);
          expect(FakeSocket.instances).toHaveLength(1);

          // The same turn: nobody dismissed it.
          receive([browsesDefault(12, 10)]);
          expect(subject()).toBe("Ada · Default browser");
          expect(trigger()).toEqual({ pinned: false, open: true });
          expect(FakeSocket.instances).toHaveLength(2);
        },
      );

      it("says so in the large view, which connects again only on request", async () => {
        const { receive } = start({ defaultBrowser: true });
        receive([browsesDefault(11, 10)]);
        const socket = accept();
        fireEvent.click(button("Expand screen"));
        fireEvent.click(button("Take control"));
        act(() => {
          socket.answer({ type: "ok" });
        });
        expire(socket);
        expect(screen.getByText(INACTIVE)).toBeInTheDocument();
        expect(controls()).toEqual([]);

        hideAndShow();
        receive([], { status: "offline" });
        receive([], { status: "online" });
        await wait(LINGER);
        expect(screen.getByText(INACTIVE)).toBeInTheDocument();
        expect(FakeSocket.instances).toHaveLength(1);

        fireEvent.click(button("Reconnect"));
        expect(screen.queryByText(INACTIVE)).not.toBeInTheDocument();
        expect(FakeSocket.instances).toHaveLength(2);
        accept();
        expect(button("Take control")).toBeEnabled();
      });

      it("connects the large view again for the bot, or closes it once small", () => {
        const { receive } = start({ defaultBrowser: true });
        receive([browsesDefault(11, 10)]);
        fireEvent.click(button("Expand screen"));
        expire(accept());
        receive([browsesDefault(12, 10)]);
        expect(screen.queryByText(INACTIVE)).not.toBeInTheDocument();
        expect(streams()).toEqual(["/api/browser/1"]);

        expire(accept());
        fireEvent.click(button("Minimize screen"));
        expect(trigger()).toEqual(CLOSED);
        expect(FakeSocket.instances).toHaveLength(2);
      });
    });

    it("frees the browser while the page is hidden", () => {
      const visibility = vi.spyOn(document, "visibilityState", "get");
      const { receive } = start({ nodes: mixed });
      receive([browses(11, 10, 9)]);
      expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
      visibility.mockReturnValue("hidden");
      fireEvent(document, new Event("visibilitychange"));
      expect(streams()).toEqual([]);
      expect(subject()).toBeNull();
    });
  });
});

describe("a screen in the address", () => {
  const nodes = [screenNode, browserNode];
  const path = () => window.location.pathname;

  /** Opens `link` in a window of its own, with the panel of chat 1. */
  function visit(
    link: string,
    overrides: Partial<Engine> = {},
    members: readonly number[] = [],
  ) {
    window.history.replaceState(null, "", link);
    const engine = fakeEngine({ defaultBrowser: true, nodes, ...overrides });
    const { rerender } = render(panel(engine, CHAT, members));
    return {
      engine,
      update: (next: Engine) => {
        rerender(panel(next, CHAT, members));
      },
    };
  }

  /** Presses Back or Forward; the browser answers later with `popstate`. */
  const travel = (delta: number) =>
    act(async () => {
      const arrived = new Promise((resolve) => {
        window.addEventListener("popstate", resolve, { once: true });
      });
      window.history.go(delta);
      await arrived;
    });

  it.each([
    ["/chats/1/screen/4", "Studio", "/api/nodes/4/screen"],
    ["/chats/1/browser/default", "Ada · Default browser", "/api/browser/1"],
    ["/chats/1/browser/9", "Ada · Cloud", "/api/nodes/9/browser/1"],
    [
      "/chats/1/browser/default/bots/2",
      "Ben · Default browser",
      "/api/browser/2",
    ],
    ["/chats/1/browser/9/bots/2", "Ben · Cloud", "/api/nodes/9/browser/2"],
  ])("opens %s as a pinned, view-only preview", async (link, title, stream) => {
    const { length } = window.history;
    const { engine, update } = visit(link, {}, [1, 2]);
    expect(subject()).toBe(title);
    expect(trigger()).toEqual({ pinned: true, open: true });
    await streaming(stream);
    accept();
    expect(button("Expand screen")).toBeInTheDocument();
    expect(controls()).toEqual([]);
    expect(lastSocket().sent).not.toContain('{"type":"take"}');
    for (const rfb of novnc.FakeRfb.instances) {
      expect(rfb.viewOnly).toBe(true);
    }

    // What the engine tells later neither connects again nor moves it.
    update({ ...engine, nodes: [...nodes] });
    update(working(engine, 10, uses(11, 10, 4), browses(12, 10, 9)));
    expect(subject()).toBe(title);
    expect(FakeSocket.history).toEqual([`+${stream}`]);
    expect(path()).toBe(link);
    expect(window.history).toHaveLength(length);
  });

  it("opens a single socket for a link under StrictMode", async () => {
    window.history.replaceState(null, "", "/chats/1/screen/4");
    render(<StrictMode>{panel(fakeEngine({ nodes }))}</StrictMode>);
    await streaming("/api/nodes/4/screen");
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("waits for the engine and its nodes before it connects", async () => {
    const { engine, update } = visit("/chats/1/screen/4", {
      status: "connecting",
      defaultBrowser: false,
      nodes: [],
    });
    expect(popup()).toHaveTextContent("Connecting to the engine.");
    // Online, but its nodes are still on their way.
    update({ ...engine, status: "online" });
    expect(popup()).toHaveTextContent("Waiting for the node");
    expect(FakeSocket.instances).toHaveLength(0);

    update({ ...engine, status: "online", nodes });
    await streaming("/api/nodes/4/screen");
    expect(subject()).toBe("Studio");
    expect(FakeSocket.instances).toHaveLength(1);
    expect(path()).toBe("/chats/1/screen/4");
  });

  it.each<{
    missing: string;
    link: string;
    change: Partial<Engine>;
    says: string;
  }>([
    {
      missing: "a node not allowed Screen",
      link: "/chats/1/screen/4",
      change: { nodes: [{ ...screenNode, scopes: 3 }, otherNode, browserNode] },
      says: "Waiting for Studio to share its screen",
    },
    {
      missing: "a node that is offline",
      link: "/chats/1/screen/4",
      change: { nodes: [{ ...screenNode, online: false }, otherNode] },
      says: "Waiting for Studio to share its screen",
    },
    {
      missing: "a node that is not paired",
      link: "/chats/1/screen/77",
      change: {},
      says: "Waiting for the node to share its screen",
    },
    {
      missing: "a node without a browser",
      link: "/chats/1/browser/4",
      change: {},
      says: "Waiting for Ada's browser on Studio",
    },
    {
      missing: "a node closed to the bot",
      link: "/chats/1/browser/9",
      change: { nodes: [screenNode, { ...browserNode, bot_ids: [2] }] },
      says: "Cloud is not open to Ada.",
    },
    {
      missing: "the default browser",
      link: "/chats/1/browser/default",
      change: { defaultBrowser: false },
      says: "Waiting for Ada's default browser",
    },
    {
      missing: "a bot of another chat",
      link: "/chats/1/browser/9/bots/2",
      change: {},
      says: "Ben is not in this chat.",
    },
    {
      missing: "a bot that does not exist",
      link: "/chats/1/browser/default/bots/88",
      change: {},
      says: "The bot of this link is not in this chat.",
    },
  ])(
    "connects to nothing else in place of $missing",
    ({ link, change, says }) => {
      visit(link, change);
      expect(popup()).toHaveTextContent(says);
      expect(subject()).toBeNull();
      expect(FakeSocket.instances).toHaveLength(0);
      expect(path()).toBe(link);
    },
  );

  it("opens a link to a guest once the chat is known to have it", async () => {
    window.history.replaceState(null, "", "/chats/1/browser/default/bots/2");
    const engine = fakeEngine({ defaultBrowser: true, nodes });
    const shown = (guests: readonly number[]) => (
      <ScreenPanel
        engine={engine}
        sessionId={CHAT}
        bot={ada}
        members={[]}
        guests={guests}
      />
    );
    const { rerender } = render(shown([]));
    expect(popup()).toHaveTextContent("Ben is not in this chat.");
    rerender(shown([2]));
    expect(subject()).toBe("Ben · Default browser");
    await streaming("/api/browser/2");
    expect(path()).toBe("/chats/1/browser/default/bots/2");
  });

  it("leaves a link to a bot of another chat by hand", async () => {
    const user = userEvent.setup();
    visit("/chats/1/browser/9/bots/2");
    await user.click(choice("Ada"));
    expect(subject()).toBe("Ada · Cloud");
    expect(
      screen.queryByRole("group", { name: "Bot" }),
    ).not.toBeInTheDocument();
    expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
    expect(path()).toBe("/chats/1/browser/9");
  });

  it("takes no screen from the address of another chat", () => {
    visit("/chats/2/screen/4");
    expect(trigger()).toEqual(CLOSED);
    expect(FakeSocket.instances).toHaveLength(0);
    expect(path()).toBe("/chats/2/screen/4");
  });

  it("follows Preview, the switch, the place, and Close, then Back and Forward", async () => {
    const user = userEvent.setup();
    visit("/chats/1");
    await user.click(button("Screen"));
    expect(path()).toBe("/chats/1");
    await user.click(button("Open"));
    expect(path()).toBe("/chats/1/screen/4");
    await user.click(choice("Browser"));
    expect(path()).toBe("/chats/1/browser/default");
    await user.click(options());
    await user.click(choice("Cloud"));
    expect(path()).toBe("/chats/1/browser/9");
    await user.click(button("Close screen"));
    expect(path()).toBe("/chats/1");
    expect(trigger()).toEqual(CLOSED);

    await travel(-1);
    expect(subject()).toBe("Ada · Cloud");
    expect(trigger()).toEqual({ pinned: true, open: true });
    await travel(-2);
    expect(subject()).toBe("Studio");
    await streaming("/api/nodes/4/screen");
    await travel(-1);
    expect(path()).toBe("/chats/1");
    expect(trigger()).toEqual(CLOSED);
    expect(streams()).toEqual([]);

    await travel(2);
    expect(subject()).toBe("Ada · Default browser");
    expect(streams()).toEqual(["/api/browser/1"]);
    expect(path()).toBe("/chats/1/browser/default");
  });

  it("follows a node chosen live, and Stop preview, which Back undoes", async () => {
    const user = userEvent.setup();
    visit("/chats/1/screen/4", { nodes: [screenNode, otherNode] });
    await streaming("/api/nodes/4/screen");
    await user.click(choice("Laptop"));
    expect(path()).toBe("/chats/1/screen/6");
    await streaming("/api/nodes/6/screen");
    await user.click(choice("Stop preview"));
    expect(path()).toBe("/chats/1");
    expect(popup()).toHaveTextContent("The screen of Laptop can be viewed");
    expect(streams()).toEqual([]);

    await travel(-1);
    expect(subject()).toBe("Laptop");
    await streaming("/api/nodes/6/screen");
    expect(popup()).not.toBeInTheDocument();
  });

  it("names the bot chosen in a group chat unless it leads", async () => {
    const user = userEvent.setup();
    visit("/chats/1", {}, [1, 2]);
    await user.click(button("Screen"));
    await user.click(choice("Browser"));
    await user.click(choice("Ben"));
    expect(path()).toBe("/chats/1");
    await user.click(button("Open"));
    expect(path()).toBe("/chats/1/browser/default/bots/2");
    await user.click(options());
    await user.click(choice("Cloud"));
    expect(path()).toBe("/chats/1/browser/9/bots/2");
  });

  it("lets go of the screen when the switch leads to the popup", async () => {
    const user = userEvent.setup();
    visit("/chats/1/screen/4", { defaultBrowser: false });
    await user.click(choice("Browser"));
    expect(popup()).toHaveTextContent("Ada is not using the browseron Cloud");
    expect(trigger()).toEqual({ pinned: true, open: true });
    expect(path()).toBe("/chats/1");
  });

  it("keeps one address and one connection for the lead, also when another takes over", () => {
    const { length } = window.history;
    const { engine } = visit("/chats/1/browser/default/bots/1", {}, [1, 2]);
    expect(path()).toBe("/chats/1/browser/default");
    cleanup();
    FakeSocket.events = [];

    const led = (bot: Bot) => (
      <ScreenPanel
        engine={engine}
        sessionId={CHAT}
        bot={bot}
        members={[1, 2]}
      />
    );
    const { rerender } = render(led(ada));
    rerender(led(ben));
    expect(subject()).toBe("Ada · Default browser");
    expect(path()).toBe("/chats/1/browser/default/bots/1");
    expect(FakeSocket.history).toEqual(["+/api/browser/1"]);
    expect(window.history).toHaveLength(length);
  });

  it("stays open under the settings", async () => {
    visit("/chats/1/screen/4");
    await streaming("/api/nodes/4/screen");
    act(() => {
      navigate("settings", "devices");
    });
    expect(path()).toBe("/settings/devices");
    expect(subject()).toBe("Studio");
    act(() => {
      navigate("settings", null);
    });
    expect(path()).toBe("/chats/1/screen/4");
    expect(FakeSocket.history).toEqual(["+/api/nodes/4/screen"]);
  });

  it("holds a screen a bot opened only while it is pinned", async () => {
    const { length } = window.history;
    const { engine, update } = visit("/chats/1");
    let now = working(engine, 10);
    const receive = (event: ChatEvent) => {
      now = after(now, event);
      update(now);
    };
    update(now);
    receive(browses(11, 10, 9));
    receive(uses(12, 10, 4));
    expect(subject()).toBe("Studio");
    await streaming("/api/nodes/4/screen");
    expect(path()).toBe("/chats/1");
    expect(window.history).toHaveLength(length);

    fireEvent.click(choice("Pin screen"));
    expect(path()).toBe("/chats/1/screen/4");
    fireEvent.click(choice("Pin screen"));
    expect(path()).toBe("/chats/1");
    expect(trigger()).toEqual({ pinned: false, open: true });
    expect(FakeSocket.history).toEqual([
      "+/api/nodes/9/browser/1",
      "-/api/nodes/9/browser/1",
      "+/api/nodes/4/screen",
    ]);

    receive(browses(13, 10, 9));
    expect(subject()).toBe("Ada · Cloud");
    expect(path()).toBe("/chats/1");
  });

  it("stays closed after Back for the turn at work on it", async () => {
    const { engine, update } = visit("/chats/1");
    const begun = working(engine, 10);
    update(begun);
    const used = after(begun, uses(11, 10, 4));
    update(used);
    fireEvent.click(choice("Pin screen"));
    await travel(-1);
    expect(trigger()).toEqual(CLOSED);
    update(after(used, uses(12, 10, 4)));
    expect(trigger()).toEqual(CLOSED);

    // The page itself still opens it.
    await travel(1);
    expect(subject()).toBe("Studio");
  });
});

describe("the app's window, hidden by closing it", () => {
  const nodes = [screenNode, browserNode];
  const hide = () => {
    fireEvent(window, new Event("croffle-hide"));
  };
  const show = () => {
    fireEvent(window, new Event("croffle-show"));
  };

  afterEach(show);

  it("ends a pinned, large takeover for good", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/chats/1/screen/4");
    render(panel(fakeEngine({ nodes })));
    await streaming("/api/nodes/4/screen");
    accept();
    const rfb = lastRfb();
    act(() => {
      rfb.emit("connect", {});
    });
    await user.click(button("Expand screen"));
    await user.click(button("Take over"));
    expect(rfb.viewOnly).toBe(false);

    hide();
    expect(streams()).toEqual([]);
    expect(rfb.disconnected).toBe(true);
    expect(trigger()).toEqual(CLOSED);
    expect(window.location.pathname).toBe("/chats/1");

    show();
    expect(trigger()).toEqual(CLOSED);
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("gives back a browser under control", async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, "", "/chats/1/browser/9");
    render(panel(fakeEngine({ nodes })));
    await streaming("/api/nodes/9/browser/1");
    const socket = accept();
    await user.click(button("Expand screen"));
    await user.click(button("Take control"));
    expect(socket.sent.at(-1)).toBe('{"type":"take"}');

    hide();
    expect(socket.closed).toBe(true);
    expect(trigger()).toEqual(CLOSED);
  });

  it("connects to nothing until it shows again, also in a chat opened meanwhile", () => {
    hide();
    let engine = working(fakeEngine({ defaultBrowser: true, nodes }), 10);
    window.history.replaceState(null, "", "/chats/1/browser/default");
    const { rerender } = render(panel(engine));
    const receive = (next: ChatEvent) => {
      engine = after(engine, next);
      rerender(panel(engine));
    };
    expect(window.location.pathname).toBe("/chats/1");
    receive(browsesDefault(11, 10));
    act(() => {
      navigate("chat", "1/browser/9");
    });
    expect(trigger()).toEqual(CLOSED);
    expect(FakeSocket.instances).toEqual([]);

    show();
    expect(trigger()).toEqual(CLOSED);
    // Hiding the window did not dismiss the turn.
    receive(browsesDefault(12, 10));
    expect(trigger()).toEqual({ pinned: false, open: true });
    expect(streams()).toEqual(["/api/browser/1"]);
  });
});

describe("openScreen", () => {
  it("fails without opening a socket when the viewer cannot load", async () => {
    const phases: ScreenPhase[] = [];
    openScreen({
      nodeId: 9,
      deviceKey: KEY,
      target: document.createElement("div"),
      onPhase: (phase) => phases.push(phase),
      load: () => Promise.reject(new Error("chunk missing")),
    });
    await waitFor(() => {
      expect(phases).toEqual([
        {
          kind: "failed",
          reason: "screen.reason.noViewer",
        },
      ]);
    });
    expect(FakeSocket.instances).toHaveLength(0);
  });

  it("builds a secure socket URL on https and drops query and fragment", async () => {
    const session = openScreen({
      nodeId: 12,
      deviceKey: KEY,
      target: document.createElement("div"),
      onPhase: vi.fn(),
      base: "https://engine.example.com:8443/app?x=1#pair=abc",
    });
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1);
    });
    const socket = lastSocket();
    expect(socket.url).toBe("wss://engine.example.com:8443/rpc/media");
    expect(socket.protocols).toBe("croffle.media.v1");
    act(() => {
      socket.open();
    });
    const [opening] = socket.sent;
    if (!(opening instanceof Uint8Array)) throw new Error("no media opening");
    expect(fromBinary(RpcMediaOpenSchema, opening)).toMatchObject({
      key: KEY,
      stream: { case: "screen", value: 12n },
    });
    session.close();
    expect(lastSocket().closed).toBe(true);
  });
});
