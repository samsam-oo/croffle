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
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  EnvelopeSchema,
  ErrorSchema,
} from "../../generated/croffle/v1/envelope_pb";
import type { Engine, NodeInfo } from "../connection";
import { openScreen, type ScreenPhase } from "./screen";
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

  readyState = FakeSocket.CONNECTING;
  binaryType = "blob";
  protocol = "";
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  readonly sent: Uint8Array[] = [];
  closed = false;

  readonly url: string;
  readonly protocols: string | string[] | undefined;

  constructor(url: string, protocols?: string | string[]) {
    this.url = url;
    this.protocols = protocols;
    FakeSocket.instances.push(this);
  }

  send(data: Uint8Array) {
    this.sent.push(data);
  }

  close() {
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

    focus() {
      this.focused += 1;
    }
  }
  return { FakeRfb };
});

vi.mock("@novnc/novnc", () => ({ default: novnc.FakeRfb }));

function fakeEngine(overrides: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 1n,
    key: KEY,
    bots: [],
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

const screenNode: NodeInfo = { id: 4, scopes: 7, online: true };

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

/** Starts a preview of node 4 and lets the engine accept it. */
async function startPreview(user: UserEvent) {
  await user.click(screen.getByRole("button", { name: "Preview" }));
  await waitFor(() => {
    expect(FakeSocket.instances).toHaveLength(1);
  });
  const socket = lastSocket();
  act(() => {
    socket.open();
    socket.receive(bytes("ready"));
  });
  return { socket, rfb: lastRfb() };
}

beforeEach(() => {
  FakeSocket.instances = [];
  novnc.FakeRfb.instances = [];
  vi.stubGlobal("WebSocket", FakeSocket);
});

describe("node grants", () => {
  it("approves a pending node with the chosen scopes", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({
      nodes: [{ id: 7, scopes: 0, online: true }],
    });
    const { rerender } = render(<ScreenPanel engine={engine} />);
    const node = screen.getByRole("group", { name: "Node 7" });
    expect(node).toHaveTextContent("Pending approval");
    expect(node).toHaveTextContent("Online");
    for (const name of ["Shell", "Files", "Screen"]) {
      expect(within(node).getByRole("checkbox", { name })).toBeChecked();
    }

    await user.click(within(node).getByRole("checkbox", { name: "Files" }));
    await user.click(
      within(node).getByRole("button", { name: "Approve node" }),
    );
    expect(engine.grant).toHaveBeenCalledWith(7, 5);

    rerender(
      <ScreenPanel
        engine={{ ...engine, nodes: [{ id: 7, scopes: 5, online: true }] }}
      />,
    );
    const approved = screen.getByRole("group", { name: "Node 7" });
    expect(approved).toHaveTextContent("Approved");
    expect(approved).toHaveTextContent("Allowed: Shell, Screen");
  });

  it("does not approve a node with no scope chosen", async () => {
    const user = userEvent.setup();
    render(
      <ScreenPanel
        engine={fakeEngine({ nodes: [{ id: 2, scopes: 0, online: false }] })}
      />,
    );
    const node = screen.getByRole("group", { name: "Node 2" });
    expect(node).toHaveTextContent("Offline");
    for (const name of ["Shell", "Files", "Screen"]) {
      await user.click(within(node).getByRole("checkbox", { name }));
    }
    expect(
      within(node).getByRole("button", { name: "Approve node" }),
    ).toBeDisabled();
  });

  it("edits and withdraws the scopes of an approved node", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [{ id: 3, scopes: 7, online: true }] });
    render(<ScreenPanel engine={engine} />);
    const node = screen.getByRole("group", { name: "Node 3" });

    await user.click(within(node).getByRole("button", { name: "Edit scopes" }));
    await user.click(within(node).getByRole("checkbox", { name: "Screen" }));
    await user.click(within(node).getByRole("button", { name: "Save scopes" }));
    expect(engine.grant).toHaveBeenLastCalledWith(3, 3);

    await user.click(within(node).getByRole("button", { name: "Withdraw" }));
    expect(engine.grant).toHaveBeenCalledTimes(1);
    await user.click(
      within(node).getByRole("button", { name: "Withdraw scopes" }),
    );
    expect(engine.grant).toHaveBeenLastCalledWith(3, 0);
  });

  it("keeps grant controls disabled while the engine is offline", () => {
    render(
      <ScreenPanel
        engine={fakeEngine({
          status: "offline",
          nodes: [{ id: 5, scopes: 0, online: true }],
        })}
      />,
    );
    expect(screen.getByRole("button", { name: "Approve node" })).toBeDisabled();
    expect(
      screen.queryByRole("button", { name: "Preview" }),
    ).not.toBeInTheDocument();
  });
});

describe("screen viewer", () => {
  it("offers a preview only for online nodes with the screen scope", () => {
    render(
      <ScreenPanel
        engine={fakeEngine({
          nodes: [
            { id: 1, scopes: 3, online: true },
            { id: 2, scopes: 4, online: false },
          ],
        })}
      />,
    );
    expect(
      screen.queryByRole("button", { name: "Preview" }),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/No screen to show/)).toBeInTheDocument();
  });

  it("authenticates, then hands the open socket to noVNC without losing bytes", async () => {
    const user = userEvent.setup();
    render(<ScreenPanel engine={fakeEngine({ nodes: [screenNode] })} />);
    await user.click(screen.getByRole("button", { name: "Preview" }));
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
    if (first === undefined) throw new Error("no frame");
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
      screen.getByRole("region", { name: "Screen of node 4" }),
    ).toContainElement(rfb.target as HTMLElement);
    expect(rfb.viewOnly).toBe(true);
    expect(rfb.scaleViewport).toBe(true);
    expect(screen.getByRole("status")).toHaveTextContent("Starting screen");
    expect(screen.getByRole("button", { name: "Take over" })).toBeDisabled();

    act(() => {
      rfb.emit("connect", {});
    });
    expect(screen.getByRole("status")).toHaveTextContent(/^Live$/);
  });

  it("gives control only in takeover and hands it back", async () => {
    const user = userEvent.setup();
    render(<ScreenPanel engine={fakeEngine({ nodes: [screenNode] })} />);
    const { rfb } = await startPreview(user);
    act(() => {
      rfb.emit("connect", {});
    });

    await user.click(screen.getByRole("button", { name: "Take over" }));
    expect(rfb.viewOnly).toBe(false);
    expect(rfb.focused).toBe(1);
    expect(screen.getByText("You have control")).toBeVisible();

    const canvas = rfb.target.querySelector("canvas");
    if (canvas === null) throw new Error("no canvas");
    fireEvent.keyDown(canvas, { key: "Escape", shiftKey: true });
    expect(rfb.viewOnly).toBe(true);
    expect(screen.getByRole("button", { name: "Take over" })).toHaveFocus();

    await user.click(screen.getByRole("button", { name: "Take over" }));
    await user.click(screen.getByRole("button", { name: "Exit takeover" }));
    expect(rfb.viewOnly).toBe(true);
  });

  it("closes the stream on stop and when the screen scope is withdrawn", async () => {
    const user = userEvent.setup();
    const engine = fakeEngine({ nodes: [screenNode] });
    const { rerender } = render(<ScreenPanel engine={engine} />);
    const first = await startPreview(user);

    await user.click(screen.getByRole("button", { name: "Stop preview" }));
    expect(first.rfb.disconnected).toBe(true);
    expect(first.socket.closed).toBe(true);

    FakeSocket.instances = [];
    const second = await startPreview(user);
    rerender(
      <ScreenPanel
        engine={{ ...engine, nodes: [{ id: 4, scopes: 3, online: true }] }}
      />,
    );
    expect(second.rfb.disconnected).toBe(true);
    expect(
      screen.getByText("Waiting for node 4 to share its screen again."),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("region", { name: "Screen of node 4" }),
    ).not.toBeInTheDocument();
  });

  it("shows the engine refusal and reconnects on request", async () => {
    const user = userEvent.setup();
    render(<ScreenPanel engine={fakeEngine({ nodes: [screenNode] })} />);
    await user.click(screen.getByRole("button", { name: "Preview" }));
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
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Another device is viewing this screen.",
    );
    expect(socket.closed).toBe(true);
    expect(novnc.FakeRfb.instances).toHaveLength(0);

    await user.click(screen.getByRole("button", { name: "Reconnect" }));
    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(2);
    });
  });

  it("reports a stream that breaks off", async () => {
    const user = userEvent.setup();
    render(<ScreenPanel engine={fakeEngine({ nodes: [screenNode] })} />);
    const { rfb } = await startPreview(user);
    act(() => {
      rfb.emit("disconnect", { clean: false });
    });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The screen stream broke off.",
    );
    expect(screen.getByRole("button", { name: "Reconnect" })).toBeEnabled();
  });

  it("sends a requested VNC login once and keeps no copy", async () => {
    const user = userEvent.setup();
    render(<ScreenPanel engine={fakeEngine({ nodes: [screenNode] })} />);
    const { rfb } = await startPreview(user);
    act(() => {
      rfb.emit("credentialsrequired", { types: ["password"] });
    });

    await user.type(screen.getByLabelText("VNC password"), "not-a-secret");
    await user.click(screen.getByRole("button", { name: "Unlock screen" }));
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

  it("opens a single socket under StrictMode", async () => {
    const user = userEvent.setup();
    render(
      <StrictMode>
        <ScreenPanel engine={fakeEngine({ nodes: [screenNode] })} />
      </StrictMode>,
    );
    await startPreview(user);
    expect(FakeSocket.instances).toHaveLength(1);
    expect(novnc.FakeRfb.instances).toHaveLength(1);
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
