import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import {
  act,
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
import type { Bot, ChatEvent, Engine, NodeInfo } from "../connection";
import { openScreen, type ScreenPhase } from "./screen";
import { ScreenPanel } from "./ScreenPanel";
import { StepShots } from "./shots";
import { plainCanvas } from "../../test/canvas";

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
  /** Every opening and closing in order, as `<+|-><path>`. */
  static history: string[] = [];

  readyState = FakeSocket.CONNECTING;
  binaryType = "blob";
  protocol = "";
  onopen: ((event: Event) => void) | null = null;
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
    FakeSocket.history.push(`+${this.path}`);
  }

  get path() {
    return new URL(this.url).pathname;
  }

  send(data: string | Uint8Array) {
    this.sent.push(data);
  }

  close() {
    if (!this.closed) {
      FakeSocket.history.push(`-${this.path}`);
    }
    this.closed = true;
    this.readyState = FakeSocket.CLOSED;
  }

  open() {
    this.readyState = FakeSocket.OPEN;
    this.protocol = "croffle.v1";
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

/** The step screenshots of the chat under test. */
let shots = new StepShots();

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
      shots={shots}
    />
  );
}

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
const popup = () => screen.queryByRole("dialog", { name: "Screen" });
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

/** The viewer's title, such as "Studio" or "Ada · Cloud"; null while closed. */
const subject = () => {
  const frame = screen.queryByLabelText("Screen preview");
  return frame === null
    ? null
    : within(frame).getByText(/(?:Studio|Laptop|Cloud|Backup|Den)$/)
        .textContent;
};
/** The source the one switch on the page has pressed. */
const source = () =>
  within(screen.getByRole("group", { name: "Screen source" }))
    .getAllByRole("button")
    .filter((choice) => choice.getAttribute("aria-pressed") === "true")
    .map((choice) => choice.textContent)
    .join();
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
  await user.click(button("Preview"));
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
  FakeSocket.history = [];
  novnc.FakeRfb.instances = [];
  shots = new StepShots();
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
    await user.tab();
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
      await press();
      expect(popup()).not.toBeInTheDocument();
      expect(trigger()).toEqual(CLOSED);
    }

    // The press takes the focus out of the popup before it clicks: closing
    // on that alone would let the click open it again.
    await user.click(opener);
    act(() => {
      button("Preview").focus();
    });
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
      screen.queryByRole("button", { name: "Preview" }),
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
      screen.queryByRole("button", { name: "Preview" }),
    ).not.toBeInTheDocument();
    expect(popup()).toHaveTextContent("No screen to show");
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
    expect(popup()).toHaveTextContent("Studio (3), view only");
    await user.click(button("Preview"));
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1);
    });
    expect(lastSocket().url).toContain("/api/nodes/6/screen");
    expect(viewed()).toBe("Screen of Studio (3)");
  });
});

describe("screen viewer", () => {
  it("authenticates, then hands the open socket to noVNC without losing bytes", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    await user.click(button("Screen"));
    await user.click(button("Preview"));
    expect(popup()).not.toBeInTheDocument();
    expect(button("Screen")).toHaveFocus();
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1);
    });
    const socket = lastSocket();
    expect(socket.url).toBe("ws://localhost:3000/api/nodes/4/screen");
    expect(socket.url).not.toContain(KEY);
    expect(socket.protocols).toBe("croffle.v1");
    expect(socket.binaryType).toBe("arraybuffer");

    act(() => {
      socket.open();
    });
    expect(socket.sent).toHaveLength(1);
    const [first] = socket.sent;
    if (!(first instanceof Uint8Array)) throw new Error("no frame");
    const auth = fromBinary(EnvelopeSchema, first).payload;
    expect(auth.case).toBe("authenticate");
    if (auth.case !== "authenticate") return;
    expect(auth.value.key).toBe(KEY);
    expect(auth.value.cursor).toBe(0n);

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
    expect(screen.getByRole("status")).toHaveTextContent(/^Live$/);
  });

  it("gives control only expanded, in takeover, and hands it back", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { rfb } = await startPreview(user);
    act(() => {
      rfb.emit("connect", {});
    });
    expect(
      screen.queryByRole("button", { name: "Take over" }),
    ).not.toBeInTheDocument();

    await user.click(button("Expand screen"));
    expect(rfb.viewOnly).toBe(true);
    await user.click(button("Take over"));
    expect(rfb.viewOnly).toBe(false);
    expect(rfb.focused).toBe(1);
    expect(screen.getByText("You have control")).toBeVisible();

    const canvas = rfb.target.querySelector("canvas");
    if (canvas === null) throw new Error("no canvas");
    fireEvent.keyDown(canvas, { key: "Escape", shiftKey: true });
    expect(rfb.viewOnly).toBe(true);
    expect(button("Take over")).toHaveFocus();

    await user.click(button("Take over"));
    await user.click(button("Exit takeover"));
    expect(rfb.viewOnly).toBe(true);

    // Minimizing always takes the control away, on the same stream.
    await user.click(button("Take over"));
    await user.click(button("Minimize screen"));
    expect(rfb.viewOnly).toBe(true);
    expect(rfb.disconnected).toBe(false);
    expect(
      screen.queryByRole("button", { name: "Exit takeover" }),
    ).not.toBeInTheDocument();
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("lets go of held keys on the built-in macOS screen when handing back", async () => {
    const release = [0x00ff_ffff, "Unidentified", false];
    expect(await handBackFrom("croffle macOS")).toEqual([release, release]);
  });

  it("sends no extra key to another VNC server when handing back", async () => {
    expect(await handBackFrom("Office Mac")).toEqual([]);
  });

  it("closes the stream on stop and when the screen scope is withdrawn", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(panel(engine));
    const first = await startPreview(user);

    await user.click(button("Stop preview"));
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

  it("stops a waiting preview from its popup", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(panel(engine));
    await startPreview(user);
    rerender(panel({ ...engine, nodes: [] }));
    expect(popup()).toHaveTextContent("Waiting for the node to share");
    await user.click(button("Stop preview"));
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
    await user.click(button("Preview"));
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
    await user.click(button("Laptop"));
    expect(popup()).toHaveTextContent("Laptop, view only");
    await user.click(button("Close screen"));
    const { socket, rfb } = await startPreview(user);
    expect(socket.url).toContain("/api/nodes/6/screen");
    act(() => {
      rfb.emit("connect", {});
    });
    await user.click(button("Expand screen"));
    await user.click(button("Take over"));
    expect(rfb.viewOnly).toBe(false);

    rerender(panel(engine, 2n));
    expect(rfb.disconnected).toBe(true);
    expect(socket.closed).toBe(true);
    expect(viewed()).toBeNull();
    await user.click(button("Screen"));
    expect(popup()).toHaveTextContent("Studio, view only");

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
    expect(popup()).toHaveTextContent("Studio, view only");
    await user.click(button("Browser"));
    expect(source()).toBe("Browser");
    expect(popup()).toHaveTextContent("Ada on Cloud, view only");
    // One bot and one node leave nothing else to choose.
    expect(
      within(screen.getByRole("dialog", { name: "Screen" })).getAllByRole(
        "group",
      ),
    ).toHaveLength(1);
    expect(FakeSocket.instances).toHaveLength(0);

    await user.click(button("Preview"));
    expect(popup()).not.toBeInTheDocument();
    expect(button("Screen")).toHaveFocus();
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
    ["no node", [], "No browser yet."],
    // An engine from before the scope never tells what a node offers.
    ["an older engine", [screenNode], "No browser yet."],
    [
      "a node not allowed",
      [{ id: 9, scopes: 7, effective: 7, online: true }],
      "allow Browser",
    ],
    [
      "a node without a browser",
      [{ id: 9, scopes: 15, effective: 7, online: true }],
      "does not offer one",
    ],
    [
      "an offline node",
      [{ ...browserNode, effective: 0, online: false }],
      "offline",
    ],
  ])(
    "says why there is no browser with %s, and leads back",
    async (_case, nodes, reason) => {
      const user = userEvent.setup();
      render(panel(fakeEngine({ nodes })));
      await user.click(button("Screen"));
      await user.click(button("Browser"));
      expect(source()).toBe("Browser");
      expect(screen.getByRole("status")).toHaveTextContent(reason);
      expect(
        screen.queryByRole("button", { name: "Preview" }),
      ).not.toBeInTheDocument();

      await user.click(button("Computer"));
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
    await user.click(button("Browser"));
    expect(screen.getByRole("status")).toHaveTextContent(
      "Connecting to the engine.",
    );
    rerender(
      panel({ ...engine, status: "online", nodes: [screenNode, browserNode] }),
    );
    expect(popup()).toHaveTextContent("Ada on Cloud, view only");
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
    await user.click(button("Browser"));
    // Only the chat's own bots, its lead first.
    expect(
      within(screen.getByRole("group", { name: "Bot" }))
        .getAllByRole("button")
        .map((choice) => choice.textContent),
    ).toEqual(["Ada", "Ben"]);
    await user.click(button("Ben"));
    await user.click(
      within(screen.getByRole("group", { name: "Browser node" })).getByRole(
        "button",
        { name: "Backup" },
      ),
    );
    // A look at the computer forgets neither.
    await user.click(button("Computer"));
    await user.click(button("Browser"));
    expect(popup()).toHaveTextContent("Ben on Backup, view only");
    await user.click(button("Preview"));
    expect(subject()).toBe("Ben · Backup");

    // Nor does one while it is live.
    await user.click(button("Computer"));
    await streaming("/api/nodes/4/screen");
    await user.click(button("Browser"));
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
      render(panel(fakeEngine({ nodes: [screenNode, browserNode] })));
      await startPreview(user);
      if (size === "large") {
        await user.click(button("Expand screen"));
      }
      expect(source()).toBe("Computer");

      await user.click(button("Browser"));
      expect(subject()).toBe("Ada · Cloud");
      expect(source()).toBe("Browser");
      expect(
        screen.getByRole(role, { name: "Screen preview" }),
      ).toBeInTheDocument();
      expect(button("Browser")).toHaveFocus();
      expect(trigger()).toEqual({ pinned: true, open: true });

      await user.click(button("Computer"));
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
        "+/api/nodes/9/browser/1",
        "-/api/nodes/9/browser/1",
        "+/api/nodes/4/screen",
      ]);
    },
  );

  it("gives up control of the browser when switched away", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode, browserNode] })));
    await user.click(button("Screen"));
    await user.click(button("Browser"));
    await user.click(button("Preview"));
    const first = accept();
    expect(
      screen.queryByRole("button", { name: "Take control" }),
    ).not.toBeInTheDocument();
    await user.click(button("Expand screen"));
    // Ends the wait for the first picture, which needs no canvas then.
    act(() => {
      first.answer({ type: "error", code: "limited" });
    });
    await user.click(button("Take control"));
    expect(first.sent.at(-1)).toBe('{"type":"take"}');
    act(() => {
      first.answer({ type: "ok" });
    });
    expect(button("Return control")).toBeInTheDocument();

    await user.click(button("Computer"));
    expect(first.closed).toBe(true);
    await streaming("/api/nodes/4/screen");
    await user.click(button("Browser"));
    accept();
    expect(button("Take control")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Return control" }),
    ).not.toBeInTheDocument();
  });

  it("explains a source it cannot switch to instead of connecting", async () => {
    const user = userEvent.setup();
    render(panel(fakeEngine({ nodes: [screenNode] })));
    const { socket } = await startPreview(user);
    await user.click(button("Browser"));
    expect(socket.closed).toBe(true);
    expect(subject()).toBeNull();
    expect(source()).toBe("Browser");
    expect(screen.getByRole("status")).toHaveTextContent("No browser yet.");
    expect(button("Screen")).toHaveFocus();

    await user.click(button("Computer"));
    expect(button("Preview")).toBeEnabled();
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("waits for a browser that went away and moves to no other node by itself", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [browserNode, otherBrowserNode] });
    const { rerender } = render(panel(engine));
    await user.click(button("Screen"));
    await user.click(button("Preview"));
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
    await user.click(button("Backup"));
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
    await user.click(button("Preview"));
    expect(trigger()).toEqual({ pinned: true, open: true });

    rerender(panel(engine, 2n));
    expect(streams()).toEqual([]);
    expect(trigger()).toEqual(CLOSED);
    await user.click(button("Screen"));
    expect(trigger()).toEqual({ pinned: true, open: true });

    rerender(panel(engine));
    expect(trigger()).toEqual(CLOSED);
    expect(popup()).not.toBeInTheDocument();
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
    expect(
      screen.queryByRole("button", { name: "Take over" }),
    ).not.toBeInTheDocument();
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

  it("stays closed for the turn it was stopped in, even after leaving the chat", () => {
    const { receive, unmount, current } = start();
    receive([uses(11, 10, 4)]);
    fireEvent.click(button("Stop preview"));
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
    fireEvent.click(button(claim));
    // Nor does it move to another node.
    receive([uses(12, 10, 6), event(13, "assistant")]);
    await wait(LINGER * 2);
    expect(viewed()).toBe("Screen of Studio");

    // Releasing it hides nothing yet; the time starts there.
    fireEvent.click(button(release));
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
    fireEvent.click(button("Preview"));
    expect(viewed()).toBe("Screen of Studio");

    receive([uses(12, 10, 6), event(13, "assistant")]);
    await wait(LINGER * 2);
    expect(viewed()).toBe("Screen of Studio");
  });

  it("offers the node in use first", () => {
    const { receive } = start();
    receive([uses(11, 10, 6)]);
    fireEvent.click(button("Stop preview"));
    expect(viewed()).toBeNull();
    fireEvent.click(button("Screen"));
    expect(popup()).toHaveTextContent("Laptop, view only");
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
    fireEvent.click(button("Pin screen"));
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
    it.each(["Screen", "Pin screen"])(
      "keeps the view as it is with %s, on the same connection",
      async (control) => {
        const { receive } = start();
        receive([uses(11, 10, 4)]);
        await streaming("/api/nodes/4/screen");
        fireEvent.click(button(control));
        expect(trigger()).toEqual({ pinned: true, open: true });
        expect(button("Pin screen")).toHaveAttribute("aria-pressed", "true");

        receive([event(12, "assistant")]);
        await wait(LINGER * 2);
        expect(viewed()).toBe("Screen of Studio");
        fireEvent.click(button(control));
        expect(trigger()).toEqual({ pinned: false, open: true });
        expect(button("Pin screen")).toHaveAttribute("aria-pressed", "false");
        expect(FakeSocket.history).toEqual(["+/api/nodes/4/screen"]);
      },
    );

    it("goes back to following the bot when unpinned during its turn", async () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      fireEvent.click(button("Screen"));
      fireEvent.click(button("Screen"));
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
      fireEvent.click(button("Preview"));
      expect(trigger()).toEqual({ pinned: true, open: true });
      await wait(LINGER * 2);
      fireEvent.click(button("Screen"));
      await wait(LINGER - 1);
      expect(viewed()).toBe("Screen of Studio");

      // Pinned again in time, it stays, and the time starts over after that.
      fireEvent.click(button("Screen"));
      await wait(LINGER * 2);
      expect(viewed()).toBe("Screen of Studio");
      fireEvent.click(button("Screen"));
      await wait(LINGER - 1);
      expect(viewed()).toBe("Screen of Studio");
      await wait(1);
      expect(viewed()).toBeNull();
      expect(trigger()).toEqual(CLOSED);
    });

    it("keeps the large view when unpinned until it is made small", async () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      fireEvent.click(button("Pin screen"));
      fireEvent.click(button("Expand screen"));
      receive([event(12, "assistant")]);
      fireEvent.click(button("Pin screen"));
      await wait(LINGER * 2);
      expect(viewed()).toBe("Screen of Studio");
      fireEvent.click(button("Minimize screen"));
      await wait(LINGER - 1);
      expect(viewed()).toBe("Screen of Studio");
      await wait(1);
      expect(viewed()).toBeNull();
    });

    it("only changes the pin of a screen it waits for", () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      receive([], { nodes: [{ ...screenNode, online: false }] });
      for (const pinned of [true, false]) {
        fireEvent.click(button("Screen"));
        expect(trigger()).toEqual({ pinned, open: true });
        expect(popup()).toHaveTextContent("Waiting for Studio");
      }
      receive([], { nodes });
      expect(viewed()).toBe("Screen of Studio");
    });

    it("is unpinned by Stop preview, and so is the next one", () => {
      const { receive } = start();
      receive([uses(11, 10, 4)]);
      fireEvent.click(button("Screen"));
      fireEvent.click(button("Stop preview"));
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
      fireEvent.click(button("Preview"));
      receive([uses(11, 10, 4)]);
      fireEvent.click(button("Screen"));
      visibility.mockReturnValue("hidden");
      fireEvent(document, new Event("visibilitychange"));
      expect(trigger()).toEqual(CLOSED);
      visibility.mockReturnValue("visible");
      fireEvent(document, new Event("visibilitychange"));
      receive([uses(12, 10, 4)]);
      expect(viewed()).toBe("Screen of Studio");
    });
  });

  describe("with step screenshots", () => {
    const choice = () =>
      screen.getByRole("checkbox", { name: "Step screenshots in chat" });
    const taken = () => shots.get().shots.map(({ cursor }) => Number(cursor));
    /** The end of the call logged at `cursor` - 1, on the screen of node 4. */
    const step = (cursor: number) => [
      uses(cursor - 1, 10, 4),
      event(cursor, "result", { text: "ok" }),
    ];

    /** The bot at work on node 4, whose screen shows live. */
    async function watch() {
      const picture = plainCanvas();
      const chat = start();
      chat.receive([uses(11, 10, 4)]);
      await streaming("/api/nodes/4/screen");
      act(() => {
        lastSocket().open();
        lastSocket().receive(bytes("ready"));
      });
      act(() => {
        lastRfb().emit("connect", {});
      });
      return { ...chat, picture };
    }

    it("takes none until asked, then one where a step changed the picture", async () => {
      const { receive, picture } = await watch();
      expect(choice()).not.toBeChecked();
      expect(choice()).toHaveAccessibleDescription(/private content/);
      receive([event(12, "result", { text: "ok" })]);
      await wait(1000);
      fireEvent.click(choice());
      await wait(1000);
      expect(taken()).toEqual([]);

      receive(step(14));
      await wait(499);
      expect(taken()).toEqual([]);
      await wait(1);
      expect(taken()).toEqual([14]);

      // Nothing new to see, a failed call, and a call that used no screen.
      receive(step(16));
      await wait(1000);
      picture.shade = 120;
      receive([uses(17, 10, 4), event(18, "error", { text: "unavailable" })]);
      receive([event(19, "ai_tool"), event(20, "result", { text: "ok" })]);
      await wait(1000);
      expect(taken()).toEqual([14]);

      receive([event(21, "assistant")]);
      await wait(1000);
      expect(taken()).toEqual([14, 21]);
    });

    it("drops them all and the one under way when turned off", async () => {
      const { receive, picture } = await watch();
      fireEvent.click(choice());
      receive(step(14));
      await wait(1000);
      picture.shade = 120;
      receive(step(16));
      fireEvent.click(choice());
      expect(choice()).not.toBeChecked();
      await wait(1000);
      expect(taken()).toEqual([]);
    });

    it("takes none of what the user did in takeover, not even after it", async () => {
      const { receive } = await watch();
      fireEvent.click(choice());
      fireEvent.click(button("Expand screen"));
      receive(step(14));
      fireEvent.click(button("Take over"));
      receive(step(16));
      await wait(1000);
      fireEvent.click(button("Exit takeover"));
      await wait(1000);
      expect(taken()).toEqual([]);

      receive(step(18));
      await wait(1000);
      expect(taken()).toEqual([18]);
    });

    it("takes none for a step the page was hidden after", async () => {
      const { receive } = await watch();
      fireEvent.click(choice());
      fireEvent.click(button("Pin screen"));
      const visibility = vi.spyOn(document, "visibilityState", "get");
      const show = (state: DocumentVisibilityState) => {
        visibility.mockReturnValue(state);
        fireEvent(document, new Event("visibilitychange"));
      };
      receive(step(14));
      show("hidden");
      receive(step(16));
      await wait(1000);
      show("visible");
      await wait(1000);
      expect(taken()).toEqual([]);
      expect(choice()).toBeChecked();
    });

    it("takes none for the backlog of a reconnect", async () => {
      const { receive } = await watch();
      fireEvent.click(choice());
      fireEvent.click(button("Pin screen"));
      receive([], { status: "offline" });
      receive(step(14), { status: "online" });
      await wait(1000);
      expect(taken()).toEqual([]);
    });

    it("drops them and turns off when the chat is left", async () => {
      const { receive, unmount } = await watch();
      fireEvent.click(choice());
      receive(step(14));
      await wait(1000);
      expect(taken()).toEqual([14]);
      unmount();
      expect(shots.get()).toMatchObject({ on: false, shots: [] });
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
      expect(source()).toBe("Browser");
      expect(trigger()).toEqual({ pinned: false, open: true });
      expect(streams()).toEqual(["/api/nodes/9/browser/1"]);
      expect(
        screen.queryByRole("button", { name: "Take control" }),
      ).not.toBeInTheDocument();
      expect(field).toHaveFocus();
      field.remove();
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

    it.each([
      {
        latest: "Ada's computer",
        events: [browses(12, 11, 9, 2n), uses(13, 10, 4)],
        first: "Computer",
        offered: "Studio, view only",
      },
      {
        latest: "Ada's browser",
        events: [uses(12, 11, 4, 2n), browses(13, 10, 9)],
        first: "Browser",
        offered: "Ada on Cloud, view only",
      },
      {
        latest: "Ben's browser",
        events: [uses(12, 10, 4), browses(13, 11, 9, 2n)],
        first: "Browser",
        offered: "Ben on Cloud, view only",
      },
      {
        latest: "work in another chat",
        events: [
          uses(12, 10, 4),
          event(13, "ai_started", { sessionId: 2n }),
          event(14, "ai_screen", { text: "13:9:browser", sessionId: 2n }),
        ],
        first: "Computer",
        offered: "Studio, view only",
      },
      {
        latest: "a turn that ended",
        events: [browses(12, 10, 9), event(13, "assistant")],
        first: "Computer",
        offered: "Studio, view only",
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
        fireEvent.click(button(claim));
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
      expect(popup()).toHaveTextContent("Studio, view only");
      expect(FakeSocket.instances).toHaveLength(0);
    });

    it("pins a source chosen by hand and follows the bot again once unpinned", async () => {
      const { receive } = start({ nodes: mixed });
      receive([uses(11, 10, 4)]);
      fireEvent.click(button("Browser"));
      expect(subject()).toBe("Ada · Cloud");
      expect(trigger()).toEqual({ pinned: true, open: true });
      receive([uses(12, 10, 4)]);
      await wait(LINGER * 2);
      expect(subject()).toBe("Ada · Cloud");

      // Unpinning alone neither moves it nor connects again.
      const { length } = FakeSocket.instances;
      fireEvent.click(button("Screen"));
      expect(subject()).toBe("Ada · Cloud");
      expect(FakeSocket.instances).toHaveLength(length);
      receive([uses(13, 10, 4)]);
      expect(subject()).toBe("Studio");
    });

    it("stays closed for the whole turn it was stopped in, but not for another bot's", () => {
      const { receive } = start({ nodes: mixed }, [1, 2]);
      receive([event(11, "ai_started", { botId: 2n })]);
      receive([browses(12, 10, 9), browses(13, 11, 9, 2n)]);
      expect(subject()).toBe("Ada · Cloud");
      fireEvent.click(button("Stop preview"));
      receive([browses(14, 10, 9), uses(15, 10, 4)]);
      expect(subject()).toBeNull();
      receive([browses(16, 11, 9, 2n)]);
      expect(subject()).toBe("Ben · Cloud");
    });

    it("stays closed when stopped after a switch away from the bot's work", () => {
      const { receive } = start({ nodes: mixed });
      receive([uses(11, 10, 4)]);
      fireEvent.click(button("Browser"));
      fireEvent.click(button("Stop preview"));
      receive([uses(12, 10, 4)]);
      expect(subject()).toBeNull();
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
          reason:
            "The screen viewer could not load. Reload the page to try again.",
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
    expect(lastSocket().url).toBe(
      "wss://engine.example.com:8443/api/nodes/12/screen",
    );
    session.close();
    expect(lastSocket().closed).toBe(true);
  });
});
