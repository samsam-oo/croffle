import { create, fromBinary, toBinary } from "@bufbuild/protobuf";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { useRef, useState, type RefObject } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import {
  EnvelopeSchema,
  ErrorSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { RpcMediaOpenSchema } from "../../generated/croffle/v1/rpc_pb";
import { Input } from "../../ui";
import { zoomByKeys, zoomKey, type ZoomStep } from "../../zoom";
import { mediaUrl } from "../screen/media";
import { offerDock } from "../screen/dock";
import type { Place } from "../screen/useCorner";
import { ViewerFrame } from "../screen/ViewerFrame";
import { BrowserViewer } from "./BrowserViewer";
import {
  MAX_ADDRESS,
  MAX_SCROLL,
  MAX_TYPE_BYTES,
  byteLength,
  nextZoom,
  pageKey,
  pagePoint,
  pictureZoom,
  typedParts,
  webAddress,
} from "./input";
import {
  CONNECT_TIMEOUT_MS,
  MAX_MISSED,
  REPLY_TIMEOUT_MS,
  SILENCE_MS,
} from "./session";

/** Not a real key; only used to prove it stays out of URLs. */
const KEY = "0123456789abcdef".repeat(4);
const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const PAGE = {
  url: "https://example.com/",
  tabs: [
    { index: 0, title: "Example", active: true },
    { index: 1, title: "Other", active: false },
  ],
};
/** The same from a service that names its tabs. */
const NAMED = {
  url: "https://example.com/",
  tabs: [
    {
      index: 0,
      title: "Example",
      active: true,
      id: "t1",
      url: "https://example.com/",
    },
    {
      index: 1,
      title: "Other",
      active: false,
      id: "t2",
      url: "https://example.com/other",
    },
  ],
  back: false,
  forward: true,
};
/** The picture of its other tab, in which the bot is not. */
const OTHER = { ...NAMED, url: "https://example.com/other", shown: "t2" };
/** The other tab is the active one. */
const MOVED = {
  url: OTHER.url,
  tabs: NAMED.tabs.map((tab) => ({ ...tab, active: !tab.active })),
};
/** The chat the view is in, and another one of the same bot. */
const TITLES: Readonly<Record<string, string>> = {
  "9": "Weekend trip",
  "6": "Rental car",
};
/** `NAMED` with these fields for its first and second tab. */
const claimed = (first: object, second: object, active = 0) => ({
  ...NAMED,
  tabs: NAMED.tabs.map((tab, index) => ({
    ...tab,
    active: index === active,
    ...(index === 0 ? first : second),
  })),
});
/** An empty tab beside another one. */
const EMPTY = {
  url: "about:blank",
  tabs: [
    { index: 0, title: "", active: true },
    { index: 1, title: "Other", active: false },
  ],
};

const PICTURES = new Set(["watch", "pause", "shown"]);

/** A WebSocket the test drives by hand. */
class FakeSocket {
  static instances: FakeSocket[] = [];

  binaryType = "blob";
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  readonly sent: (string | Uint8Array)[] = [];
  closed = false;
  readonly url: string;
  readonly protocols: string | string[] | undefined;

  constructor(url: string, protocols?: string | string[]) {
    this.url = url;
    this.protocols = protocols;
    FakeSocket.instances.push(this);
  }

  send(data: string | Uint8Array) {
    this.sent.push(data);
  }

  close() {
    this.closed = true;
  }

  binary(data: ArrayLike<number>) {
    const buffer = new ArrayBuffer(data.length);
    new Uint8Array(buffer).set(data);
    this.onmessage?.(new MessageEvent("message", { data: buffer }));
  }

  json(value: unknown) {
    this.onmessage?.(
      new MessageEvent("message", { data: JSON.stringify(value) }),
    );
  }

  /** The JSON messages sent so far; the view always gives them a `type`. */
  messages(): { type: string }[] {
    return this.sent.flatMap((data) =>
      typeof data === "string" ? [JSON.parse(data) as { type: string }] : [],
    );
  }

  /** Those that wait for an answer. */
  requests() {
    return this.messages().filter(({ type }) => !PICTURES.has(type));
  }

  /** The types of those about pictures, which nothing answers. */
  pictures() {
    return this.messages().flatMap(({ type }) =>
      PICTURES.has(type) ? [type] : [],
    );
  }
}

/** The window around the view, which stays when the view is remounted. */
function Host({
  nodeId = 4,
  botId = 7,
  large = true,
  working = false,
  resize,
}: {
  /** Null for the default browser. */
  readonly nodeId?: number | null;
  readonly botId?: number;
  readonly large?: boolean;
  /** The bot acts in the browser now, for this chat. */
  readonly working?: boolean;
  /** Gets what the page's own button for the window does. */
  readonly resize?: RefObject<((large: boolean) => void) | null>;
}) {
  const bot = { id: botId, name: "Ada", sessionId: 1n };
  const [expanded, setExpanded] = useState(large);
  const [previewWidth, setPreviewWidth] = useState<number | null>(null);
  const [previewPlace, setPreviewPlace] = useState<Place | null>(null);
  const [attempt, setAttempt] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  const picture = useRef<HTMLButtonElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <ViewerFrame
      box={box}
      picture={picture}
      trigger={trigger}
      {...(resize === undefined ? {} : { resize })}
      id="screen"
      title="Ada"
      face={bot}
      viewKey={String(botId)}
      onOpenLarge={null}
      source="browser"
      sources={["browser"]}
      onSwitch={() => undefined}
      choices={null}
      computers={{ count: 0, cards: () => null }}
      live={{
        pinned: false,
        onPin: () => undefined,
        expanded,
        onExpand: setExpanded,
      }}
      onStop={() => undefined}
      onClose={() => undefined}
      previewWidth={previewWidth}
      onPreviewWidth={setPreviewWidth}
      previewPlace={previewPlace}
      onPreviewPlace={setPreviewPlace}
    >
      <BrowserViewer
        key={`${String(botId)}:${String(attempt)}`}
        bot={bot}
        worker={working ? bot : null}
        nodeId={nodeId}
        chat="9"
        chatTitle={(chat) => TITLES[chat] ?? null}
        title={nodeId === null ? "Ada · Default browser" : "Ada · Studio"}
        deviceKey={KEY}
        expanded={expanded}
        onRetry={() => {
          setAttempt((current) => current + 1);
        }}
        onIdle={() => undefined}
      />
    </ViewerFrame>
  );
}

function lastSocket(): FakeSocket {
  const socket = FakeSocket.instances.at(-1);
  if (socket === undefined) throw new Error("no socket");
  return socket;
}

const button = (name: string) => screen.getByRole("button", { name });
const surface = () => screen.getByRole("img", { name: /^Picture of the page/ });
const field = () =>
  screen.getByLabelText<HTMLTextAreaElement>("Type on the page");
const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

/** Delivers a message, such as the answer to the outstanding request. */
async function reply(socket: FakeSocket, value: unknown) {
  await act(async () => {
    socket.json(value);
    await Promise.resolve();
  });
}

/** Pushes a picture without waiting until it is drawn. */
function push(
  socket: FakeSocket,
  page: typeof PAGE = PAGE,
  image: readonly number[] = PNG,
) {
  socket.json({ type: "frame", ...page });
  socket.binary(image);
}

/** Pushes a picture and has it drawn. */
async function frame(
  socket: FakeSocket,
  page: typeof PAGE = PAGE,
  image: readonly number[] = PNG,
) {
  await act(async () => {
    push(socket, page, image);
    await vi.advanceTimersByTimeAsync(0);
  });
}

/** Opens the view, large unless told otherwise, and shows its first picture. */
async function open(large = true, page: typeof PAGE = PAGE, working = false) {
  const view = render(<Host large={large} working={working} />);
  const socket = lastSocket();
  act(() => {
    socket.onopen?.(new Event("open"));
    socket.binary(new TextEncoder().encode("ready"));
  });
  await frame(socket, page);
  return { socket, view };
}

/** Opens the large view, takes control, and shows the picture after it. */
async function control(page: typeof PAGE = PAGE) {
  const { socket, view } = await open(true, page);
  const take = button("Take control");
  act(() => {
    take.focus();
  });
  fireEvent.click(take);
  expect(socket.requests().at(-1)).toEqual({ type: "take" });
  await reply(socket, { type: "ok" });
  await frame(socket, page);
  const from = socket.requests().length;
  return {
    socket,
    view,
    /** The requests sent since control began. */
    actions: () => socket.requests().slice(from),
  };
}

function click(clientX: number, clientY: number) {
  const at = { pointerId: 1, isPrimary: true, button: 0, clientX, clientY };
  fireEvent.pointerDown(surface(), at);
  fireEvent.pointerUp(surface(), at);
}

/** What Enter does in the field of the address. */
function enter(address: HTMLElement) {
  const form = address.closest("form");
  if (form === null) throw new Error("no form");
  fireEvent.submit(form);
}

/** A click, a key, text, and the wheel on the picture. */
function poke() {
  click(100, 200);
  fireEvent.keyDown(field(), { key: "Tab" });
  fireEvent.input(field(), { target: { value: "a" } });
  fireEvent.wheel(surface(), { deltaY: 10 });
}

/** What takes, cancels, or returns control, or types on the page. */
const controls = () =>
  screen.queryAllByRole("button", { name: /take|control|keyboard/i });

beforeEach(() => {
  vi.useFakeTimers();
  FakeSocket.instances = [];
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.stubGlobal(
    "createImageBitmap",
    vi.fn(() =>
      Promise.resolve({ width: 1000, height: 500, close: () => undefined }),
    ),
  );
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    drawImage: () => undefined,
  } as unknown as null);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(
    new DOMRect(0, 0, 500, 500),
  );
  HTMLElement.prototype.setPointerCapture = () => undefined;
});

afterEach(() => {
  // Unmounts while the socket and the clock are still the fake ones.
  cleanup();
  vi.useRealTimers();
});

describe("connection", () => {
  it("authenticates in the first frame, never in the URL", async () => {
    const { socket } = await open();
    expect(socket.url).toBe("ws://localhost:3000/rpc/media");
    expect(socket.protocols).toBe("croffle.media.v1");
    const [first] = socket.sent;
    if (!(first instanceof Uint8Array)) throw new Error("no frame");
    const opening = fromBinary(RpcMediaOpenSchema, first);
    expect(opening.key).toBe(KEY);
    expect(opening.stream).toMatchObject({
      case: "browser",
      value: { bot: 7n, node: 4n },
    });
    expect(screen.getByLabelText("Address")).toHaveValue("example.com");
    expect(screen.getByRole("status")).toHaveTextContent("View only");
  });

  it("reaches the default browser through no node", () => {
    render(<Host nodeId={null} />);
    const socket = lastSocket();
    expect(socket.url).toBe("ws://localhost:3000/rpc/media");
    expect(socket.protocols).toBe("croffle.media.v1");
    expect(mediaUrl("https://engine.example.com:8443/app?x=1#pair=abc")).toBe(
      "wss://engine.example.com:8443/rpc/media",
    );
  });

  it("removes a locked page", async () => {
    render(<Host nodeId={null} />);
    const socket = lastSocket();
    act(() => {
      socket.binary(new TextEncoder().encode("ready"));
    });
    await frame(socket);
    expect(screen.getByLabelText("Address")).toHaveValue("example.com");
    await reply(socket, { type: "error", code: "forbidden" });
    expect(screen.getByRole("alert")).toHaveTextContent("Vault");
    expect(screen.getByLabelText("Address")).toHaveValue("");
    expect(
      screen.queryByRole("img", { name: /Example/ }),
    ).not.toBeInTheDocument();
    expect(socket.closed).toBe(true);
  });

  it("withdraws a pending default takeover instead of waiting for a grant", async () => {
    render(<Host nodeId={null} />);
    const socket = lastSocket();
    act(() => {
      socket.binary(new TextEncoder().encode("ready"));
    });
    await frame(socket);
    fireEvent.click(button("Take control"));
    expect(socket.requests().at(-1)).toEqual({ type: "take" });
    fireEvent.click(button("Cancel takeover"));
    expect(socket.closed).toBe(true);
    expect(screen.getByRole("alert")).toHaveTextContent("cancelled");
  });

  it.each(["forbidden", "unavailable"])(
    "blames no node when the default browser is refused as %s, and opens no other",
    async (code) => {
      render(<Host nodeId={null} />);
      act(() => {
        lastSocket().binary(
          toBinary(
            EnvelopeSchema,
            create(EnvelopeSchema, {
              payload: { case: "error", value: create(ErrorSchema, { code }) },
            }),
          ),
        );
      });
      expect(screen.getByRole("alert")).not.toHaveTextContent(/node/i);
      await wait(60_000);
      expect(FakeSocket.instances).toHaveLength(1);
      fireEvent.click(button("Reconnect"));
      expect(lastSocket().url).toBe("ws://localhost:3000/rpc/media");
    },
  );

  it("wants pictures only while the page is visible, and confirms each", async () => {
    const { socket } = await open();
    expect(socket.pictures()).toEqual(["watch", "shown"]);
    await frame(socket);
    expect(socket.pictures()).toEqual(["watch", "shown", "shown"]);

    const visibility = vi.spyOn(document, "visibilityState", "get");
    visibility.mockReturnValue("hidden");
    fireEvent(document, new Event("visibilitychange"));
    expect(socket.pictures().at(-1)).toBe("pause");
    // One that was on its way is confirmed all the same.
    await frame(socket);
    expect(socket.pictures().at(-1)).toBe("shown");
    visibility.mockReturnValue("visible");
    fireEvent(document, new Event("visibilitychange"));
    expect(socket.pictures().at(-1)).toBe("watch");
  });

  it("asks for none when it is opened hidden", () => {
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    render(<Host />);
    const socket = lastSocket();
    act(() => {
      socket.binary(new TextEncoder().encode("ready"));
    });
    expect(socket.messages()).toEqual([]);
  });

  it("skips to the latest picture while one is drawn, confirming all", async () => {
    const { socket } = await open();
    const drawn = vi.mocked(createImageBitmap);
    const picture = { width: 1000, height: 500, close: () => undefined };
    let finish: (() => void) | undefined;
    drawn.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = () => {
            resolve(picture);
          };
        }),
    );
    drawn.mockClear();
    const before = socket.pictures().length;
    const later = { ...PAGE, url: "https://example.com/later" };
    await act(async () => {
      push(socket);
      push(socket);
      push(socket, later);
      await vi.advanceTimersByTimeAsync(0);
    });
    // The second is confirmed though it is never drawn.
    expect(drawn).toHaveBeenCalledTimes(1);
    expect(socket.pictures().slice(before)).toEqual(["shown"]);
    await act(async () => {
      finish?.();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(drawn).toHaveBeenCalledTimes(2);
    expect(socket.pictures().slice(before)).toEqual([
      "shown",
      "shown",
      "shown",
    ]);
    expect(screen.getByLabelText("Address")).toHaveValue("example.com/later");
  });

  it("shows a new address and new tabs without a new picture", async () => {
    const { socket } = await open();
    const before = socket.messages().length;
    await reply(socket, {
      type: "page",
      ...PAGE,
      url: "https://example.com/a",
    });
    expect(screen.getByLabelText("Address")).toHaveValue("example.com/a");
    expect(socket.messages()).toHaveLength(before);
  });

  it("stays live on a page that does not change, but not without the engine", async () => {
    const { socket } = await open();
    for (let turn = 0; turn < 3; turn += 1) {
      await wait(SILENCE_MS - 1);
      await reply(socket, { type: "alive" });
    }
    expect(screen.getByRole("status")).toHaveTextContent("View only");
    await wait(SILENCE_MS);
    expect(socket.closed).toBe(true);
    expect(screen.getByRole("alert")).toHaveTextContent("was lost");
  });

  it("explains a refusal and reconnects only on request, view only", async () => {
    render(<Host />);
    const socket = lastSocket();
    act(() => {
      socket.binary(
        toBinary(
          EnvelopeSchema,
          create(EnvelopeSchema, {
            payload: {
              case: "error",
              value: create(ErrorSchema, { code: "forbidden" }),
            },
          }),
        ),
      );
    });
    expect(screen.getByRole("alert")).toHaveTextContent("does not allow");
    expect(socket.closed).toBe(true);
    await wait(60_000);
    expect(FakeSocket.instances).toHaveLength(1);
    fireEvent.click(button("Reconnect"));
    expect(FakeSocket.instances).toHaveLength(2);
    expect(button("Take control")).toBeDisabled();
  });

  it("gives up on an engine that does not answer", async () => {
    render(<Host />);
    await wait(CONNECT_TIMEOUT_MS);
    expect(lastSocket().closed).toBe(true);
    expect(screen.getByRole("alert")).toHaveTextContent("did not answer");
  });

  it("waits for a busy node and a restarting browser, but not forever", async () => {
    const { socket } = await open();
    for (let turn = 0; turn < MAX_MISSED + 2; turn += 1) {
      await reply(socket, { type: "missed", code: "limited" });
    }
    expect(screen.getByRole("alert")).toHaveTextContent("The node is busy");
    await frame(socket);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    // A single miss is not worth a word.
    await reply(socket, { type: "missed", code: "unavailable" });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    for (let turn = 1; turn < MAX_MISSED - 1; turn += 1) {
      await reply(socket, { type: "missed", code: "unavailable" });
    }
    expect(screen.getByRole("alert")).toHaveTextContent("Trying again");
    expect(socket.closed).toBe(false);
    await reply(socket, { type: "missed", code: "unavailable" });
    expect(socket.closed).toBe(true);
  });

  it("explains a refusal that comes instead of an announced picture", async () => {
    const { socket } = await open();
    act(() => {
      socket.json({ type: "frame", ...PAGE });
      socket.json({ type: "error", code: "unauthorized" });
    });
    expect(screen.getByRole("alert")).toHaveTextContent("no longer paired");
  });

  it("closes on unmount and for another bot", async () => {
    const { socket, view } = await control();
    view.rerender(<Host botId={8} />);
    expect(socket.closed).toBe(true);
    const next = lastSocket();
    expect(next.url).toBe("ws://localhost:3000/rpc/media");
    expect(next.protocols).toBe("croffle.media.v1");
    act(() => {
      next.onopen?.(new Event("open"));
    });
    const [opening] = next.sent;
    if (!(opening instanceof Uint8Array)) throw new Error("no media opening");
    expect(fromBinary(RpcMediaOpenSchema, opening)).toMatchObject({
      key: KEY,
      stream: { case: "browser", value: { bot: 8n, node: 4n } },
    });
    expect(
      screen.queryByRole("button", { name: "Return control to Ada" }),
    ).not.toBeInTheDocument();
    view.unmount();
    expect(lastSocket().closed).toBe(true);
  });
});

describe("size", () => {
  it("shows only the picture while small and keeps it when expanded", async () => {
    const { socket } = await open(false);
    const picture = surface();
    expect(screen.queryByLabelText("Address")).not.toBeInTheDocument();
    expect(controls()).toEqual([]);
    expect(field().closest("[inert]")).not.toBeNull();
    poke();

    fireEvent.click(button("Expand screen"));
    expect(surface()).toBe(picture);
    expect(screen.getByLabelText("Address")).toHaveValue("example.com");
    expect(button("Take control")).toBeEnabled();
    fireEvent.click(button("Minimize screen"));
    expect(surface()).toBe(picture);
    expect(FakeSocket.instances).toHaveLength(1);
    expect(socket.closed).toBe(false);
    expect(socket.requests()).toEqual([]);
  });

  it("sends the page nothing and keeps the picture while it is resized", async () => {
    const bounds = document.createElement("style");
    bounds.textContent =
      "[data-corner] { min-width: 192px; max-width: 640px; }";
    document.head.append(bounds);
    try {
      const { socket } = await open(false);
      const picture = surface();
      const sent = socket.sent.length;
      const small = screen.getByRole("group", { name: "Screen preview" });
      const handle = screen.getByRole("separator", {
        name: "Resize screen preview",
      });
      const at = { pointerId: 1, isPrimary: true, button: 0 };
      fireEvent.pointerDown(handle, { ...at, clientX: 100 });
      fireEvent.pointerMove(handle, { ...at, clientX: 60 });
      fireEvent.pointerUp(handle, { ...at, clientX: 60 });
      fireEvent.click(handle, { detail: 1 });
      // The box is 500px wide as it starts, at the right.
      expect(small.style.getPropertyValue("--screen-preview-width")).toBe(
        "540px",
      );
      fireEvent.keyDown(handle, { key: "Home" });
      expect(small.style.getPropertyValue("--screen-preview-width")).toBe(
        "192px",
      );

      expect(small).toBeInTheDocument();
      expect(surface()).toBe(picture);
      expect(FakeSocket.instances).toHaveLength(1);
      expect(socket.closed).toBe(false);
      expect(socket.sent).toHaveLength(sent);
    } finally {
      bounds.remove();
    }
  });

  it("gives control back when minimized, without the text being composed", async () => {
    const { socket, actions } = await control();
    fireEvent.compositionStart(field());
    fireEvent.input(field(), { target: { value: "한" } });
    fireEvent.click(button("Minimize screen"));
    expect(actions()).toEqual([{ type: "release" }]);
    expect(controls()).toEqual([]);
    expect(field().closest("[inert]")).not.toBeNull();
    poke();
    await reply(socket, { type: "ok" });
    poke();

    fireEvent.click(button("Expand screen"));
    expect(button("Take control")).toBeEnabled();
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(field()).toHaveValue("");
    expect(actions()).toEqual([{ type: "release" }]);
  });

  it("takes back a request for control when minimized", async () => {
    const { socket } = await open();
    fireEvent.click(button("Take control"));
    fireEvent.click(button("Minimize screen"));
    expect(controls()).toEqual([]);
    await reply(socket, { type: "ok" });
    poke();
    fireEvent.click(button("Expand screen"));
    expect(button("Take control")).toBeEnabled();
    poke();
    expect(socket.requests()).toEqual([{ type: "take" }, { type: "release" }]);
  });

  it("sends nothing for a drag that moves the view", async () => {
    const { socket } = await open(false);
    const picture = button("Move screen preview");
    const at = { pointerId: 1, isPrimary: true, button: 0 };
    fireEvent.pointerDown(picture, { ...at, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(picture, { ...at, clientX: 60, clientY: 200 });
    fireEvent.pointerUp(picture, { ...at, clientX: 60, clientY: 200 });
    fireEvent.click(picture, { detail: 1 });
    fireEvent.keyDown(picture, { key: "ArrowDown" });
    expect(socket.requests()).toEqual([]);
    // The click that ended the drag did not expand it.
    expect(button("Move screen preview")).toBe(picture);
    expect(FakeSocket.instances).toHaveLength(1);
  });

  it("leaves the focus and Escape to the chat while small, also when it fails", async () => {
    render(<Input aria-label="Chat" />);
    const chat = screen.getByLabelText("Chat");
    chat.focus();
    const outer = vi.fn();
    document.addEventListener("keydown", outer, true);
    try {
      const { socket } = await open(false);
      fireEvent.keyDown(chat, { key: "Escape" });
      expect(outer).toHaveBeenCalledOnce();
      act(() => {
        socket.onclose?.(new CloseEvent("close"));
      });
      expect(screen.getByRole("alert")).toHaveTextContent("was lost");
      expect(chat).toHaveFocus();
      fireEvent.click(button("Reconnect"));
      expect(FakeSocket.instances).toHaveLength(2);
      expect(button("Expand screen")).toBeInTheDocument();
    } finally {
      document.removeEventListener("keydown", outer, true);
    }
  });
});

describe("control", () => {
  it("sends no input before control is confirmed and the page shown again", async () => {
    const { socket } = await open();
    click(100, 200);
    fireEvent.click(button("Take control"));
    click(100, 200);
    await reply(socket, { type: "ok" });
    // The picture is still the one from before the bot stopped.
    click(100, 200);
    await frame(socket);
    click(100, 200);
    expect(socket.requests()).toEqual([
      { type: "take" },
      { type: "pointer", x: 200, y: 150 },
    ]);
  });

  it("drops waiting input when control is returned with Shift+Esc", async () => {
    const { socket, actions } = await control();
    fireEvent.keyDown(field(), { key: "Tab" });
    fireEvent.keyDown(field(), { key: "Enter" });
    fireEvent.keyDown(field(), { key: "Escape", shiftKey: true });
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(actions()).toEqual([{ type: "press", key: "Tab" }]);
    await reply(socket, { type: "ok" });
    await reply(socket, { type: "ok" });
    expect(actions()).toEqual([
      { type: "press", key: "Tab" },
      { type: "release" },
    ]);
    expect(button("Take control")).toHaveFocus();
  });

  it("keeps Escape from the dialog around while in control", async () => {
    const outer = vi.fn();
    document.addEventListener("keydown", outer, true);
    try {
      const { actions } = await control();
      fireEvent.keyDown(field(), { key: "Escape" });
      fireEvent.keyDown(field(), { key: "Escape", shiftKey: true });
      // Still held down after control ended.
      fireEvent.keyDown(document.body, {
        key: "Escape",
        shiftKey: true,
        repeat: true,
      });
      expect(outer).not.toHaveBeenCalled();
      expect(actions()).toEqual([{ type: "press", key: "Escape" }]);

      fireEvent.keyDown(document.body, { key: "Escape" });
      expect(outer).toHaveBeenCalledOnce();
    } finally {
      document.removeEventListener("keydown", outer, true);
    }
  });

  it("gives control back when it was cancelled while waiting for the bot", async () => {
    const { socket } = await open();
    fireEvent.click(button("Take control"));
    fireEvent.click(button("Cancel takeover"));
    await reply(socket, { type: "ok" });
    expect(socket.requests()).toEqual([{ type: "take" }, { type: "release" }]);
  });

  it("drops the rest and says so when an action fails or control is lost", async () => {
    const { socket, actions } = await control();
    fireEvent.keyDown(field(), { key: "Tab" });
    fireEvent.keyDown(field(), { key: "Enter" });
    await reply(socket, { type: "error", code: "unavailable" });
    expect(screen.getByRole("alert")).toHaveTextContent("could not do that");
    expect(button("Return control to Ada")).toBeInTheDocument();
    await frame(socket);

    fireEvent.keyDown(field(), { key: "Home" });
    await reply(socket, { type: "error", code: "conflict" });
    expect(screen.getByRole("alert")).toHaveTextContent("no longer have");
    expect(button("Take control")).toBeEnabled();
    expect(actions()).toEqual([
      { type: "press", key: "Tab" },
      { type: "press", key: "Home" },
    ]);
  });

  it("closes the connection, which returns control, when no reply comes", async () => {
    const { socket } = await control();
    fireEvent.keyDown(field(), { key: "Tab" });
    // The engine is there, and so are pictures, but no answer.
    for (let time = 0; time < REPLY_TIMEOUT_MS; time += 10_000) {
      expect(socket.closed).toBe(false);
      await frame(socket);
      await wait(10_000);
    }
    expect(socket.closed).toBe(true);
    expect(button("Reconnect")).toBeEnabled();
  });

  it.each([
    ["conflict", "Another device has control"],
    ["unavailable", "Could not take control"],
  ])("says why it was refused as %s and stays view only", async (code, why) => {
    const { socket } = await open();
    fireEvent.click(button("Take control"));
    await reply(socket, { type: "error", code });
    expect(screen.getByRole("alert")).toHaveTextContent(why);
    expect(button("Take control")).toBeEnabled();
    poke();
    expect(socket.requests()).toEqual([{ type: "take" }]);
    expect(socket.closed).toBe(false);
  });

  it("offers only to reconnect once control is forbidden", async () => {
    const { socket } = await open();
    fireEvent.click(button("Take control"));
    await reply(socket, { type: "error", code: "forbidden" });
    expect(screen.getByRole("alert")).toHaveTextContent("does not allow");
    expect(socket.closed).toBe(true);
    expect(
      screen.queryByRole("button", { name: /take/i }),
    ).not.toBeInTheDocument();
    poke();
    expect(socket.requests()).toEqual([{ type: "take" }]);

    // The next connection starts without it.
    fireEvent.click(button("Reconnect"));
    expect(FakeSocket.instances).toHaveLength(2);
    expect(button("Take control")).toBeDisabled();
  });
});

describe("input", () => {
  it.each(["full", "beside", "phone"] as const)(
    "clicks only the centered picture in the %s layout",
    async (layout) => {
      if (layout === "phone") {
        vi.stubGlobal("matchMedia", () => ({
          matches: true,
          addEventListener: () => undefined,
          removeEventListener: () => undefined,
        }));
      }
      offerDock(layout === "beside" ? 480 : null);
      try {
        const { actions } = await control();
        expect(surface().closest("[data-layout]")).toHaveAttribute(
          "data-layout",
          layout,
        );
        click(100, 124.9);
        click(100, 375);
        expect(actions()).toEqual([]);
        click(250, 250);
        expect(actions()).toEqual([{ type: "pointer", x: 500, y: 250 }]);
      } finally {
        act(() => {
          offerDock(null);
        });
      }
    },
  );

  it("does not click a picture that another tab is replacing", async () => {
    const { socket, actions } = await control();
    fireEvent.click(button("Other"));
    click(100, 200);
    await reply(socket, { type: "ok" });
    click(100, 200);
    expect(actions()).toEqual([{ type: "tab", index: 1 }]);
    await frame(socket);
    click(100, 200);
    expect(actions()).toHaveLength(2);
  });

  it("shows pictures while an action runs, and clicks on none of them", async () => {
    const { socket, actions } = await control();
    fireEvent.click(button("Reload"));
    const loading = { ...PAGE, url: "https://example.com/loading" };
    await frame(socket, loading);
    expect(screen.getByLabelText("Address")).toHaveValue("example.com/loading");
    expect(screen.getByText("Waiting for the page")).toBeInTheDocument();
    click(100, 200);
    expect(actions()).toEqual([{ type: "reload" }]);

    await reply(socket, { type: "ok" });
    click(100, 200);
    expect(actions()).toHaveLength(1);
    // The first one from after it is enough.
    await frame(socket);
    expect(
      screen.getByText("You are in control · Ada waits"),
    ).toBeInTheDocument();
    click(100, 200);
    expect(actions()).toHaveLength(2);
  });

  it("does not take a picture still being drawn for one after the action", async () => {
    const { socket, actions } = await control();
    let finish: (() => void) | undefined;
    vi.mocked(createImageBitmap).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = () => {
            resolve({ width: 1000, height: 500, close: () => undefined });
          };
        }),
    );
    await frame(socket);
    fireEvent.click(button("Back"));
    await reply(socket, { type: "ok" });
    await act(async () => {
      finish?.();
      await vi.advanceTimersByTimeAsync(0);
    });
    click(100, 200);
    expect(actions()).toEqual([{ type: "back" }]);
    // Nor is a new address without a picture.
    await reply(socket, {
      type: "page",
      ...PAGE,
      url: "https://example.com/a",
    });
    click(100, 200);
    expect(actions()).toHaveLength(1);
    await frame(socket);
    click(100, 200);
    expect(actions()).toHaveLength(2);
  });

  it("sends input on the same page without waiting for any picture", async () => {
    const { socket, actions } = await control();
    // Two pictures that are never drawn do not hold it up.
    vi.mocked(createImageBitmap).mockReturnValue(new Promise(() => undefined));
    await frame(socket);
    await frame(socket);
    click(100, 200);
    fireEvent.wheel(surface(), { deltaY: 10 });
    fireEvent.input(field(), { target: { value: "a" } });
    for (let turn = 0; turn < 3; turn += 1) {
      await reply(socket, { type: "ok" });
    }
    expect(actions().map(({ type }) => type)).toEqual([
      "pointer",
      "scroll",
      "type",
    ]);
  });

  it("right-clicks the page instead of opening a menu here", async () => {
    const { socket, actions } = await control();
    const press = { pointerId: 1, isPrimary: true, clientX: 100, clientY: 200 };
    const right = { type: "pointer", x: 200, y: 150, button: "right" };
    fireEvent.pointerDown(surface(), { ...press, button: 2 });
    expect(fireEvent.contextMenu(surface())).toBe(false);
    expect(actions()).toEqual([]);
    fireEvent.pointerUp(surface(), { ...press, button: 2 });
    expect(actions()).toEqual([right]);
    await reply(socket, { type: "ok" });

    // Control makes it one only on a Mac.
    const withControl = { ...press, button: 0, ctrlKey: true };
    fireEvent.pointerDown(surface(), withControl);
    fireEvent.pointerUp(surface(), withControl);
    await reply(socket, { type: "ok" });
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Macintosh");
    fireEvent.pointerDown(surface(), withControl);
    fireEvent.pointerUp(surface(), withControl);
    expect(actions().slice(1)).toEqual([
      { type: "pointer", x: 200, y: 150 },
      right,
    ]);

    // The menu key opens it on what has the focus.
    expect(fireEvent.contextMenu(field())).toBe(false);
  });

  it("leaves a right click to the app while only viewing", async () => {
    const { socket } = await open();
    const press = { pointerId: 1, isPrimary: true, button: 2 };
    fireEvent.pointerDown(surface(), press);
    expect(fireEvent.contextMenu(surface())).toBe(true);
    fireEvent.pointerUp(surface(), press);
    expect(socket.requests()).toEqual([]);
  });

  it("types composed text once, before the click that ended it", async () => {
    const { socket, actions } = await control();
    fireEvent.compositionStart(field());
    fireEvent.compositionUpdate(field(), { data: "한" });
    fireEvent.input(field(), { target: { value: "한" } });
    fireEvent.keyDown(field(), { key: "Enter", isComposing: true });
    expect(actions()).toEqual([]);

    click(100, 200);
    fireEvent.compositionEnd(field(), { data: "한" });
    await reply(socket, { type: "ok" });
    expect(actions()).toEqual([
      { type: "type", text: "한" },
      { type: "pointer", x: 200, y: 150 },
    ]);
    expect(field()).toHaveValue("");
  });

  it("joins what is typed and scrolled while a reply is awaited", async () => {
    const { socket, actions } = await control();
    fireEvent.keyDown(field(), { key: "Tab" });
    for (const value of ["a", "b", "c"]) {
      fireEvent.input(field(), { target: { value } });
    }
    fireEvent.wheel(surface(), { deltaY: 10 });
    fireEvent.wheel(surface(), { deltaY: 15 });
    for (let turn = 0; turn < 3; turn += 1) {
      await reply(socket, { type: "ok" });
    }
    expect(actions()).toEqual([
      { type: "press", key: "Tab" },
      { type: "type", text: "abc" },
      { type: "scroll", delta: 50 },
    ]);

    // However far it was turned, one message scrolls only so much.
    for (let turn = 0; turn < 3; turn += 1) {
      fireEvent.wheel(surface(), { deltaY: MAX_SCROLL });
      await reply(socket, { type: "alive" });
    }
    await reply(socket, { type: "ok" });
    expect(actions().slice(3)).toEqual([
      { type: "scroll", delta: MAX_SCROLL },
      { type: "scroll", delta: MAX_SCROLL },
    ]);
  });

  /** Whether the browser around may still zoom on `key`. */
  const zoomKeyDown = (key: string, on: Element = field()) =>
    fireEvent.keyDown(on, { key, metaKey: true });
  const pictures = (width: number) => {
    vi.mocked(createImageBitmap).mockResolvedValue({
      width,
      height: width / 2,
      close: () => undefined,
    });
  };

  it("zooms the page in steps and sends only the last one still waiting", async () => {
    pictures(1280);
    const { socket, actions } = await control();
    expect(zoomKeyDown("-")).toBe(false);
    zoomKeyDown("-");
    zoomKeyDown("-");
    expect(screen.getByText("75%")).toBeInTheDocument();
    expect(actions()).toEqual([{ type: "zoom", percent: 90 }]);
    // Where a click would land is not known until the next picture.
    click(100, 200);
    await reply(socket, { type: "ok" });
    await reply(socket, { type: "ok" });
    expect(actions()).toEqual([
      { type: "zoom", percent: 90 },
      { type: "zoom", percent: 75 },
    ]);
    pictures(1707);
    await frame(socket);
    // The next step starts from what the picture shows.
    zoomKeyDown("+");
    expect(actions().at(-1)).toEqual({ type: "zoom", percent: 80 });
    await reply(socket, { type: "ok" });
    zoomKeyDown("0");
    expect(actions().at(-1)).toEqual({ type: "zoom", percent: 100 });
    expect(screen.getByText("100%")).toBeInTheDocument();
    await wait(1500);
    expect(screen.queryByText("100%")).not.toBeInTheDocument();
  });

  it("goes on from the real zoom when the browser knows none", async () => {
    pictures(1280);
    const { socket, actions } = await control();
    zoomKeyDown("+");
    await reply(socket, { type: "error", code: "invalid" });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The browser could not do that.",
    );
    await frame(socket);
    expect(button("Return control to Ada")).toBeEnabled();
    zoomKeyDown("+");
    expect(actions()).toEqual([
      { type: "zoom", percent: 110 },
      { type: "zoom", percent: 110 },
    ]);
  });

  it.each([
    { said: {}, picture: 1280, next: 110 },
    { said: { width: 1280 }, picture: 1600, next: 90 },
    { said: { width: 1536 }, picture: 1536, next: 110 },
    { said: { width: 1536 }, picture: 1920, next: 90 },
    // What makes no sense is taken for nothing said.
    { said: { width: "1536" }, picture: 1280, next: 110 },
    { said: { width: 0 }, picture: 1280, next: 110 },
    { said: { width: 15.5 }, picture: 1280, next: 110 },
  ])(
    "reads the zoom off a picture of $picture with $said, and clicks its pixels",
    async ({ said, picture, next }) => {
      pictures(picture);
      const { socket, actions } = await control({ ...NAMED, ...said });
      click(250, 250);
      await reply(socket, { type: "ok" });
      zoomKeyDown("+");
      expect(actions()).toEqual([
        { type: "pointer", x: picture / 2, y: expect.any(Number) as number },
        { type: "zoom", percent: next },
      ]);
    },
  );

  it("types composed text before it zooms", async () => {
    pictures(1280);
    const { socket, actions } = await control();
    fireEvent.compositionStart(field());
    fireEvent.input(field(), { target: { value: "가" } });
    zoomKeyDown("-");
    await reply(socket, { type: "ok" });
    expect(actions()).toEqual([
      { type: "type", text: "가" },
      { type: "zoom", percent: 90 },
    ]);
    expect(field()).toHaveFocus();
  });

  it("leaves the zoom keys to the browser around elsewhere", async () => {
    pictures(1280);
    const { actions } = await control();
    expect(zoomKeyDown("-", screen.getByLabelText("Address"))).toBe(true);
    expect(actions()).toEqual([]);
    fireEvent.click(button("Return control to Ada"));
    expect(zoomKeyDown("-", button("Take control"))).toBe(true);
  });

  it("zooms only the page while its keys go there in an app that zooms itself", async () => {
    pictures(1280);
    const calls: unknown[] = [];
    mockIPC((command, args) => {
      calls.push([command, args]);
    });
    document.documentElement.dataset["croffleZoom"] = "true";
    onTestFinished(() => {
      delete document.documentElement.dataset["croffleZoom"];
      clearMocks();
    });
    zoomByKeys();
    const { actions } = await control();
    const press = async (key: string, on: Element) => {
      fireEvent.keyDown(on, { key, ctrlKey: true });
      await wait(0);
    };
    await press("-", field());
    expect(actions()).toEqual([{ type: "zoom", percent: 90 }]);
    // Also at the end of its sizes, where nothing is left to do.
    for (let step = 0; step < 8; step += 1) await press("-", field());
    expect(screen.getByText("50%")).toBeInTheDocument();
    expect(calls).toEqual([]);

    await press("-", screen.getByLabelText("Address"));
    expect(calls).toEqual([["zoom_page", { step: -1 }]]);
    fireEvent.click(button("Return control to Ada"));
    await press("+", button("Take control"));
    expect(calls).toEqual([
      ["zoom_page", { step: -1 }],
      ["zoom_page", { step: 1 }],
    ]);
    expect(actions().filter(({ type }) => type === "zoom")).toHaveLength(1);
  });

  it("refuses an address with a login and opens a plain one in a new tab", async () => {
    const { actions } = await control();
    fireEvent.click(button("New tab"));
    const address = screen.getByLabelText("Address for a new tab");
    expect(address).toHaveFocus();
    fireEvent.change(address, {
      target: { value: "https://user:pass@example.com" },
    });
    enter(address);
    expect(screen.getByRole("alert")).toHaveTextContent("without a login");
    fireEvent.change(address, { target: { value: "example.com/a" } });
    enter(address);
    expect(actions()).toEqual([
      { type: "new_tab", url: "https://example.com/a" },
    ]);
  });
});

describe("other tabs", () => {
  const status = () => screen.getByRole("status");
  /** The media query of the phone's layout matches. */
  const onPhone = () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: true,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
  };

  it("looks at one without control and leaves the bot in its own", async () => {
    const { socket } = await open(true, NAMED, true);
    expect(status()).toHaveTextContent("Ada is working");
    const drawn = vi.mocked(createImageBitmap);
    drawn.mockClear();
    const confirmed = socket.pictures().length;
    fireEvent.click(button("Other"));
    expect(socket.requests()).toEqual([{ type: "view", tab: "t2" }]);
    // Already on its way, and not of the tab looked at.
    await frame(socket, NAMED);
    expect(drawn).not.toHaveBeenCalled();
    expect(socket.pictures()).toHaveLength(confirmed + 1);
    expect(screen.getByLabelText("Address")).toHaveValue("example.com/other");

    await frame(socket, OTHER);
    expect(drawn).toHaveBeenCalledOnce();
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
    expect(status()).toHaveTextContent("Ada works in another tab");
    fireEvent.click(screen.getByRole("button", { name: /^Example/ }));
    await frame(socket, NAMED);
    expect(status()).toHaveTextContent("Ada is working");
    expect(socket.requests()).toEqual([
      { type: "view", tab: "t2" },
      { type: "view", tab: null },
    ]);
  });

  it("follows the bot again once the tab looked at is gone, or it is small", async () => {
    const { socket } = await open(true, NAMED);
    fireEvent.click(button("Other"));
    await frame(socket, OTHER);
    await frame(socket, { ...NAMED, tabs: NAMED.tabs.slice(0, 1) });
    expect(surface()).toHaveAccessibleName("Picture of the page Example");

    await frame(socket, NAMED);
    fireEvent.click(button("Other"));
    await frame(socket, OTHER);
    fireEvent.click(button("Minimize screen"));
    expect(socket.requests().at(-1)).toEqual({ type: "view", tab: null });
    await frame(socket, NAMED);
    expect(surface()).toHaveAccessibleName("Picture of the page Example");
  });

  it("controls the tab looked at, before any other input", async () => {
    const { socket } = await open(true, NAMED);
    fireEvent.click(button("Other"));
    await frame(socket, OTHER);
    fireEvent.click(button("Take control"));
    // The engine is back at the bot's tab, which is not to be shown.
    await frame(socket, NAMED);
    await reply(socket, { type: "ok" });
    click(100, 200);
    await frame(socket, NAMED);
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
    await reply(socket, { type: "ok" });
    click(100, 200);
    await frame(socket, MOVED);
    click(100, 200);
    expect(socket.requests()).toEqual([
      { type: "view", tab: "t2" },
      { type: "take" },
      { type: "tab", index: 1 },
      { type: "pointer", x: 200, y: 150 },
    ]);
    // The active tab is followed from then on.
    await reply(socket, { type: "ok" });
    await frame(socket, NAMED);
    expect(surface()).toHaveAccessibleName("Picture of the page Example");
  });

  it("keeps the tab looked at when control is refused", async () => {
    const { socket } = await open(true, NAMED);
    fireEvent.click(button("Other"));
    await frame(socket, OTHER);
    fireEvent.click(button("Take control"));
    await reply(socket, { type: "error", code: "conflict" });
    expect(socket.requests().at(-1)).toEqual({ type: "view", tab: "t2" });
    await frame(socket, OTHER);
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
  });

  it("closes the tab in the picture by its name, only in control", async () => {
    const { socket } = await open(true, NAMED);
    fireEvent.click(button("Close Example"));
    fireEvent.click(button("New tab"));
    fireEvent.click(button("Forward"));
    expect(socket.requests()).toEqual([]);
    fireEvent.click(button("Take control"));
    await reply(socket, { type: "ok" });
    await frame(socket, NAMED);
    expect(button("Back")).toBeDisabled();
    expect(button("Forward")).toBeEnabled();
    fireEvent.click(button("Close Example"));
    expect(socket.requests().at(-1)).toEqual({ type: "close_tab", tab: "t1" });
  });

  it("offers an old service only what it can do", async () => {
    const { socket } = await open();
    fireEvent.click(button("Other"));
    expect(button("Other")).toHaveAttribute("aria-disabled", "true");
    expect(socket.requests()).toEqual([]);
    fireEvent.click(button("Take control"));
    await reply(socket, { type: "ok" });
    await frame(socket);
    fireEvent.click(button("Close Example"));
    expect(socket.requests().at(-1)).toEqual({ type: "close_tab" });
  });

  it("keeps the view when a tab has no picture, and asks for the next", async () => {
    onPhone();
    const { socket } = await open(true, NAMED);
    fireEvent.click(button("2 tabs"));
    expect(socket.requests()).toEqual([{ type: "thumbnail", tab: "t1" }]);
    await reply(socket, { type: "error", code: "limited" });
    expect(socket.requests().at(-1)).toEqual({ type: "thumbnail", tab: "t2" });
    vi.mocked(createImageBitmap).mockClear();
    await act(async () => {
      socket.json({ type: "thumbnail", tab: "t2" });
      socket.binary(PNG);
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(createImageBitmap).toHaveBeenCalledOnce();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    const cards = within(screen.getByRole("list", { name: "Browser tabs" }));
    fireEvent.click(cards.getByRole("button", { name: "Other" }));
    expect(socket.requests().at(-1)).toEqual({ type: "view", tab: "t2" });
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
    await wait(10_000);
    expect(socket.requests()).toHaveLength(3);
  });

  it("asks an old service for no pictures of tabs", async () => {
    onPhone();
    const { socket } = await open();
    fireEvent.click(button("2 tabs"));
    const cards = within(screen.getByRole("list", { name: "Browser tabs" }));
    fireEvent.click(cards.getByRole("button", { name: "Other" }));
    await wait(10_000);
    expect(socket.requests()).toEqual([]);
  });
});

describe("tabs of chats", () => {
  const status = () => screen.getByRole("status");
  const views = (socket: FakeSocket) =>
    socket.requests().filter(({ type }) => type === "view");
  const strip = () =>
    within(screen.getByRole("group", { name: "Browser tabs" }));

  it("names the chat of a tab and what goes on, and leaves others as they are", async () => {
    await open(true, claimed({ chat: "9", busy: true }, { chat: "6" }));
    expect(
      strip().getByRole("button", {
        name: "Example, Weekend trip, Working",
      }),
    ).toHaveTextContent(/^EExample$/);
    // Only a tab of another chat shows whose it is.
    expect(
      strip().getByRole("button", { name: "Other, Rental car" }),
    ).toHaveTextContent("OtherRental car");
    expect(status()).toHaveTextContent("Ada Weekend trip Working");
    cleanup();

    await open(true, NAMED);
    expect(
      strip().getByRole("button", { name: /^Example ?Ada is here$/ }),
    ).toBeInTheDocument();
    expect(strip().getByRole("button", { name: "Other" })).toBeEnabled();
    expect(status()).toHaveTextContent("View only");
  });

  it("names the bot for a chat that is not known here", async () => {
    await open(true, claimed({ chat: "77", busy: true }, {}));
    expect(
      strip().getByRole("button", { name: "Example, Ada, Working" }),
    ).toHaveTextContent("ExampleAda");
    expect(status()).toHaveTextContent(/^Ada Working$/);
  });

  it.each([9, "", "0", "-9", "9x", "12345678901234567890", null])(
    "takes the chat %j for none, along with its work",
    async (chat) => {
      const { socket } = await open(
        true,
        claimed({ chat, busy: true }, { busy: true }),
      );
      expect(socket.closed).toBe(false);
      expect(
        strip().getByRole("button", { name: /^Example ?Ada is here$/ }),
      ).toBeInTheDocument();
      expect(status()).toHaveTextContent("View only");
    },
  );

  it("takes only true for work", async () => {
    await open(true, claimed({ chat: "9", busy: "yes" }, {}));
    expect(
      strip().getByRole("button", { name: "Example, Weekend trip" }),
    ).toBeInTheDocument();
    expect(status()).toHaveTextContent("View only");
  });

  it("shows the bot's work for another chat, in the small view as well", async () => {
    const { socket } = await open(
      false,
      claimed({ chat: "6", busy: true }, {}),
    );
    expect(status()).toHaveTextContent("Ada Rental car Working");
    // It goes on elsewhere, and only the list of tabs changes.
    await reply(socket, {
      type: "page",
      ...claimed({}, { chat: "6", busy: true }),
    });
    expect(status()).toHaveTextContent("Ada works in another tab");
    await reply(socket, { type: "page", ...claimed({}, { chat: "6" }) });
    expect(status()).toHaveTextContent("View only");
  });

  it("says on the cards of a phone which chat has a tab", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: true,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    await open(true, claimed({ chat: "9", busy: true }, { chat: "77" }));
    fireEvent.click(button("2 tabs"));
    const cards = within(screen.getByRole("list", { name: "Browser tabs" }));
    const [first, second] = cards.getAllByRole("listitem");
    expect(
      cards.getByRole("button", { name: "Example, Weekend trip, Working" }),
    ).toHaveAttribute("aria-current", "true");
    expect(first).toHaveTextContent("Weekend tripWorking");
    expect(
      cards.getByRole("button", { name: "Other, Ada" }),
    ).toBeInTheDocument();
    expect(second).not.toHaveTextContent("Working");
  });

  it("shows the tab of its own chat first, whichever is active", async () => {
    const mine = claimed({ chat: "6", busy: true }, { chat: "9" });
    const { socket } = await open(true, mine);
    expect(views(socket)).toEqual([{ type: "view", tab: "t2" }]);
    // The picture of the active tab came first, but was not for this chat.
    expect(createImageBitmap).not.toHaveBeenCalled();
    await frame(socket, { ...mine, shown: "t2" } as typeof PAGE);
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
    expect(status()).toHaveTextContent("Ada works in another tab");
    // Neither its becoming active nor another's changes that.
    await frame(socket, claimed({ chat: "6" }, { chat: "9", busy: true }, 1));
    await frame(socket, { ...mine, shown: "t2" } as typeof PAGE);
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
    expect(views(socket)).toHaveLength(1);
  });

  it("goes to its own tab once the chat gets one, and back without it", async () => {
    const { socket } = await open(true, claimed({ chat: "6" }, {}));
    expect(views(socket)).toEqual([]);
    const mine = claimed({ chat: "6" }, { chat: "9" });
    await reply(socket, { type: "page", ...mine });
    expect(views(socket)).toEqual([{ type: "view", tab: "t2" }]);
    await frame(socket, { ...mine, shown: "t2" } as typeof PAGE);
    await reply(socket, {
      type: "page",
      ...claimed({ chat: "6" }, {}),
      shown: "t2",
    });
    expect(views(socket).at(-1)).toEqual({ type: "view", tab: null });
  });

  it("stays at a tab the user chose until they go back or make it small", async () => {
    const mine = claimed({ chat: "9" }, { chat: "6", busy: true });
    const { socket } = await open(true, mine);
    fireEvent.click(button("Other, Rental car, Working"));
    const other = { ...mine, shown: "t2" } as typeof PAGE;
    await frame(socket, other);
    await reply(socket, { type: "page", ...other });
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
    expect(views(socket)).toEqual([{ type: "view", tab: "t2" }]);

    fireEvent.click(button("Example, Weekend trip"));
    expect(views(socket).at(-1)).toEqual({ type: "view", tab: "t1" });
    await frame(socket, mine);
    fireEvent.click(button("Other, Rental car, Working"));
    await frame(socket, other);
    fireEvent.click(button("Minimize screen"));
    expect(views(socket).at(-1)).toEqual({ type: "view", tab: "t1" });
  });

  it("keeps an active tab the user chose once another one is active", async () => {
    const { socket } = await open(
      true,
      claimed({ chat: "9" }, { chat: "6" }, 1),
    );
    await frame(socket, {
      ...claimed({ chat: "9" }, { chat: "6" }, 1),
      shown: "t1",
    } as typeof PAGE);
    fireEvent.click(button("Other, Rental car"));
    expect(views(socket).at(-1)).toEqual({ type: "view", tab: "t2" });
    await frame(socket, claimed({ chat: "9" }, { chat: "6" }, 1));
    const moved = claimed({ chat: "9" }, { chat: "6" });
    await frame(socket, { ...moved, shown: "t2" } as typeof PAGE);
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
    expect(views(socket)).toHaveLength(2);
  });

  it("leaves the user in control where they are, and goes back after it", async () => {
    const mine = claimed({ chat: "9" }, { chat: "6" });
    const { socket } = await control(mine);
    fireEvent.click(button("Other, Rental car"));
    expect(socket.requests().at(-1)).toEqual({ type: "tab", index: 1 });
    await reply(socket, { type: "ok" });
    await frame(socket, claimed({ chat: "9" }, { chat: "6" }, 1));
    expect(surface()).toHaveAccessibleName("Picture of the page Other");
    expect(views(socket)).toEqual([]);

    fireEvent.click(button("Return control to Ada"));
    expect(views(socket)).toEqual([]);
    await reply(socket, { type: "ok" });
    expect(views(socket)).toEqual([{ type: "view", tab: "t1" }]);
  });
});

describe("on the way between two sizes", () => {
  interface Motion {
    readonly element: Element;
    readonly keyframes: Keyframe[] | PropertyIndexedKeyframes;
    readonly options: KeyframeAnimationOptions;
    cancelled: boolean;
    onfinish: (() => void) | null;
  }
  let motions: Motion[] = [];
  let reduced = false;

  beforeEach(() => {
    motions = [];
    reduced = false;
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: reduced && query.includes("reduced-motion"),
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    HTMLElement.prototype.animate = function (keyframes, options) {
      const motion = {
        element: this,
        keyframes,
        options,
        cancelled: false,
        onfinish: null,
        cancel() {
          motion.cancelled = true;
        },
      } as Motion & { cancel: () => void };
      motions.push(motion);
      return motion as unknown as Animation;
    };
    // The small card, with the page in it, lies in a corner of the large one.
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        return this.closest("[data-corner]") === null
          ? new DOMRect(0, 0, 500, 500)
          : new DOMRect(400, 0, 100, 50);
      },
    );
    onTestFinished(() => {
      Reflect.deleteProperty(HTMLElement.prototype, "animate");
    });
  });

  /** The motions that are part of the zoom on its way. */
  const running = () => motions.filter(({ cancelled }) => !cancelled);
  const finish = async (of: readonly Motion[]) => {
    await act(async () => {
      for (const { onfinish } of of) onfinish?.();
      await vi.advanceTimersByTimeAsync(0);
    });
  };

  it("moves the window and its picture over one time and curve", async () => {
    await open(false);
    fireEvent.click(button("Expand screen"));
    const moving = running().filter(
      ({ keyframes }) => "transform" in keyframes || "scale" in keyframes,
    );
    expect(moving.map(({ element }) => element)).toContain(surface());
    // The window, the page in it, and the picture on that.
    expect(moving).toHaveLength(3);
    const timings = moving.map(({ options }) => options);
    expect(new Set(timings.map((timing) => JSON.stringify(timing))).size).toBe(
      1,
    );
    expect(timings[0]?.duration).toBeGreaterThanOrEqual(360);
    expect(timings[0]?.duration).toBeLessThanOrEqual(400);
    const window = screen.getByRole("dialog");
    expect(window.style.boxShadow).toBe("none");
    await finish(running());
    expect(window.style.boxShadow).toBe("");
    expect(window.style.backgroundColor).toBe("");
  });

  it("holds the latest picture until it is there, confirming the others", async () => {
    const { socket } = await open(false);
    const drawn = vi.mocked(createImageBitmap);
    drawn.mockClear();
    const before = socket.pictures().length;
    const shown = () => socket.pictures().slice(before);
    fireEvent.click(button("Expand screen"));
    const later = { ...PAGE, url: "https://example.com/later" };
    await frame(socket);
    await frame(socket);
    await frame(socket, later);
    expect(drawn).not.toHaveBeenCalled();
    expect(shown()).toEqual(["shown", "shown"]);
    expect(screen.getByLabelText("Address")).toHaveValue("example.com");

    await finish(running());
    expect(drawn).toHaveBeenCalledOnce();
    expect(shown()).toEqual(["shown", "shown", "shown"]);
    expect(screen.getByLabelText("Address")).toHaveValue("example.com/later");
    await frame(socket);
    expect(drawn).toHaveBeenCalledTimes(2);
  });

  it("turns around on the way, also from outside the window, and ends once", async () => {
    const resize: RefObject<((large: boolean) => void) | null> = {
      current: null,
    };
    render(<Host large={false} resize={resize} />);
    const socket = lastSocket();
    act(() => {
      socket.onopen?.(new Event("open"));
      socket.binary(new TextEncoder().encode("ready"));
    });
    await frame(socket);
    const drawn = vi.mocked(createImageBitmap);
    drawn.mockClear();
    act(() => {
      resize.current?.(true);
    });
    const there = running();
    expect(there).not.toEqual([]);
    act(() => {
      resize.current?.(false);
    });
    expect(there.every(({ cancelled }) => cancelled)).toBe(true);
    await frame(socket);
    // The end of the first comes too late to mean anything.
    await finish(there);
    expect(drawn).not.toHaveBeenCalled();
    await finish(running());
    expect(drawn).toHaveBeenCalledOnce();
    expect(button("Expand screen")).toBeInTheDocument();
  });

  it("is there at once with reduced motion", async () => {
    reduced = true;
    const { socket } = await open(false);
    const drawn = vi.mocked(createImageBitmap);
    drawn.mockClear();
    fireEvent.click(button("Expand screen"));
    expect(motions).toEqual([]);
    expect(button("Minimize screen")).toBeInTheDocument();
    await frame(socket);
    expect(drawn).toHaveBeenCalledOnce();
  });
});

describe("zoom of the picture", () => {
  const finger = (id: number, clientX: number, clientY: number) => ({
    pointerId: id,
    isPrimary: id === 1,
    pointerType: "touch",
    button: 0,
    clientX,
    clientY,
  });
  const tap = (clientX: number, clientY: number) => {
    fireEvent.pointerDown(surface(), finger(1, clientX, clientY));
    fireEvent.pointerUp(surface(), finger(1, clientX, clientY));
  };
  /** Two fingers move apart, to twice their distance. */
  const pinch = () => {
    fireEvent.pointerDown(surface(), finger(1, 100, 250));
    fireEvent.pointerDown(surface(), finger(2, 200, 250));
    fireEvent.pointerMove(surface(), finger(1, 50, 250));
    fireEvent.pointerMove(surface(), finger(2, 250, 250));
    fireEvent.pointerUp(surface(), finger(1, 50, 250));
    fireEvent.pointerUp(surface(), finger(2, 250, 250));
  };

  beforeEach(() => {
    // The room is 500 pixels wide and high, and the boxes in it follow the
    // transform, as they would in a browser.
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(500);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(500);
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        const layer = this instanceof HTMLCanvasElement && this.parentElement;
        const transform = layer ? layer.style.transform : "";
        // Left out where it is zero.
        const [, x = 0, y = 0] =
          /translate\((-?[\d.]+)px(?:, (-?[\d.]+)px)?\)/.exec(transform) ?? [];
        const [, scale = 1] = /scale\(([\d.]+)\)/.exec(transform) ?? [];
        const size = 500 * Number(scale);
        return new DOMRect(Number(x), Number(y), size, size);
      },
    );
  });

  it("clicks the pixel under the finger, and nothing while pinching", async () => {
    const { actions } = await control(NAMED);
    tap(150, 250);
    pinch();
    expect(actions()).toEqual([{ type: "pointer", x: 300, y: 250 }]);
    act(() => {
      lastSocket().json({ type: "ok" });
    });
    // Twice as large around the middle of the pinch, now filling the room.
    tap(150, 250);
    act(() => {
      lastSocket().json({ type: "ok" });
    });
    tap(250, 300);
    expect(actions().slice(1)).toEqual([
      { type: "pointer", x: 300, y: 250 },
      { type: "pointer", x: 400, y: 300 },
    ]);
  });

  it("keeps a short picture centered while enlarged", async () => {
    vi.mocked(createImageBitmap).mockResolvedValue({
      width: 1000,
      height: 200,
      close: () => undefined,
    });
    const { actions } = await control();
    pinch();
    // At twice the fitted scale the 200px-high picture spans y=150..350.
    tap(150, 149.9);
    tap(150, 350);
    expect(actions()).toEqual([]);
    tap(150, 250);
    expect(actions()).toEqual([{ type: "pointer", x: 300, y: 100 }]);
  });

  it.each([
    { movement: 1000, edge: 0, pixel: 0 },
    { movement: -1000, edge: 499.9, pixel: 499 },
  ])(
    "keeps the page edge $pixel reachable after panning and takeover",
    async ({ movement, edge, pixel }) => {
      const { socket } = await open(true, NAMED);
      tap(250, 250);
      tap(250, 250);
      fireEvent.pointerDown(surface(), finger(1, 250, 250));
      fireEvent.pointerMove(surface(), finger(1, 250, movement));
      fireEvent.pointerUp(surface(), finger(1, 250, movement));
      expect(socket.requests()).toEqual([]);

      fireEvent.click(button("Take control"));
      await reply(socket, { type: "ok" });
      await frame(socket, NAMED);
      tap(250, edge);
      expect(socket.requests()).toEqual([
        { type: "take" },
        { type: "pointer", x: 500, y: pixel },
      ]);
    },
  );

  it("is only the user's and ends with the tab", async () => {
    const { socket } = await open(true, NAMED);
    const layer = surface().parentElement;
    tap(150, 100);
    tap(150, 100);
    expect(layer?.style.transform).toContain("scale(2.5)");
    expect(socket.requests()).toEqual([]);
    fireEvent.click(button("Other"));
    await frame(socket, OTHER);
    expect(layer?.style.transform).toBe("");
  });
});

describe("empty tab", () => {
  /** A picture with other bytes than the empty one. */
  const WRITTEN = [...PNG, 1];
  /** Whether the picture drawn has a single dark pixel, its very last. */
  let marked = false;

  const start = () =>
    within(screen.getByRole("region", { name: "Browser page" })).queryByText(
      "New tab",
    );

  beforeEach(() => {
    marked = false;
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
      drawImage: () => undefined,
      getImageData: (_x: number, top: number, width: number, rows: number) => {
        const data = new Uint8ClampedArray(width * rows * 4).fill(255);
        // The pictures here are 500 pixels high.
        if (marked && top + rows === 500) data[data.length - 4] = 0;
        return { data };
      },
    } as unknown as null);
  });

  it("is not taken for one before the first picture", () => {
    render(<Host />);
    const socket = lastSocket();
    expect(start()).not.toBeInTheDocument();
    act(() => {
      socket.onopen?.(new Event("open"));
      socket.binary(new TextEncoder().encode("ready"));
    });
    act(() => {
      socket.json({ type: "frame", ...EMPTY });
    });
    expect(start()).not.toBeInTheDocument();
  });

  it("does not cover a page that is still white", async () => {
    await open();
    expect(start()).not.toBeInTheDocument();
    expect(screen.getByLabelText("Address")).toHaveValue("example.com");
  });

  it("uncovers a page whose picture stays white", async () => {
    const { socket } = await open(true, EMPTY);
    expect(start()).toBeInTheDocument();
    await reply(socket, { type: "page", ...PAGE });
    expect(start()).not.toBeInTheDocument();
    await reply(socket, { type: "page", ...EMPTY });
    expect(start()).toBeInTheDocument();
  });

  it("does not cover what was written to about:blank", async () => {
    const { socket } = await open(true, EMPTY);
    expect(start()).toBeInTheDocument();

    marked = true;
    await frame(socket, EMPTY, WRITTEN);
    expect(start()).not.toBeInTheDocument();
    expect(screen.getByLabelText("Address")).toHaveValue(EMPTY.url);

    marked = false;
    await frame(socket, EMPTY);
    expect(start()).toBeInTheDocument();
  });

  it.each([
    ["small", false],
    ["large", true],
  ])("follows the bot from tab to tab while %s", async (_name, large) => {
    const { socket } = await open(large, EMPTY);
    const picture = surface();
    expect(start()).toBeInTheDocument();
    poke();

    // The bot goes to the other tab, and back.
    await frame(socket, {
      url: PAGE.url,
      tabs: EMPTY.tabs.map((tab) => ({ ...tab, active: !tab.active })),
    });
    expect(start()).not.toBeInTheDocument();
    await frame(socket, EMPTY);
    expect(start()).toBeInTheDocument();

    // The stream is one throughout, and nothing but pictures was asked for.
    expect(surface()).toBe(picture);
    expect(FakeSocket.instances).toHaveLength(1);
    expect(socket.requests()).toEqual([]);
  });

  it("stays through a change of size without asking the browser for anything", async () => {
    const { socket } = await open(false, EMPTY);
    fireEvent.click(button("Expand screen"));
    expect(start()).toBeInTheDocument();
    // The bare "about:blank" says nothing to the user.
    expect(screen.getByLabelText("Address")).toHaveValue("");
    fireEvent.click(button("Minimize screen"));
    expect(start()).toBeInTheDocument();
    expect(FakeSocket.instances).toHaveLength(1);
    expect(socket.requests()).toEqual([]);
  });

  it("gives the page no input, only the address entered", async () => {
    const { socket, actions } = await control(EMPTY);
    const address = screen.getByLabelText("Address");
    expect(address).toHaveFocus();
    act(() => {
      field().focus();
    });
    click(100, 200);
    expect(address).toHaveFocus();
    poke();
    expect(field()).toHaveValue("");
    expect(actions()).toEqual([]);

    // What is being entered outlasts the next picture.
    fireEvent.change(address, { target: { value: "example.com/a" } });
    await frame(socket, EMPTY);
    expect(address).toHaveValue("example.com/a");
    enter(address);
    const opened = { type: "open", url: "https://example.com/a" };
    expect(actions()).toEqual([opened]);

    // Until the page is shown, there is still none to press on.
    expect(start()).toBeInTheDocument();
    poke();
    await reply(socket, { type: "ok" });
    poke();
    await frame(socket);
    expect(start()).not.toBeInTheDocument();
    click(100, 200);
    expect(actions()).toEqual([opened, { type: "pointer", x: 200, y: 150 }]);
  });

  it("moves the focus from the address when control is lost", async () => {
    const { socket } = await control(EMPTY);
    const address = screen.getByLabelText("Address");
    expect(address).toHaveFocus();
    fireEvent.change(address, { target: { value: "example.com" } });
    fireEvent.click(button("Reload"));
    await reply(socket, { type: "error", code: "conflict" });
    expect(button("Take control")).toHaveFocus();
    expect(address).toHaveValue("");
    expect(start()).toBeInTheDocument();
  });

  it("leaves for another tab once that is shown", async () => {
    const { socket, actions } = await control(EMPTY);
    fireEvent.click(button("Other"));
    await reply(socket, { type: "ok" });
    expect(start()).toBeInTheDocument();
    poke();
    await frame(socket);
    expect(start()).not.toBeInTheDocument();
    expect(actions()).toEqual([{ type: "tab", index: 1 }]);
  });

  it.each([
    ["an empty tab", EMPTY, "a page", PAGE],
    ["a page", PAGE, "an empty tab", EMPTY],
  ])(
    "drops a press that began on %s and ended on %s",
    async (_from, before, _to, after) => {
      const { socket, actions } = await control(before);
      const at = {
        pointerId: 1,
        isPrimary: true,
        button: 0,
        clientX: 100,
        clientY: 200,
      };
      fireEvent.pointerDown(surface(), at);
      await frame(socket, after);
      fireEvent.pointerUp(surface(), at);
      expect(actions()).toEqual([]);
    },
  );
});

describe("input values", () => {
  it.each([
    ["localhost:3000", "https://localhost:3000/"],
    ["http://example.com", "http://example.com/"],
    ["javascript:alert(1)", null],
    ["file:///etc/passwd", null],
    ["me@example.com", null],
    ["two words", null],
    ["", null],
  ])("reads the address %j as %j", (input, url) => {
    expect(webAddress(input)).toBe(url);
  });

  it("measures the longest address as it is sent", () => {
    const start = "https://example.com/";
    const longest = start + "a".repeat(MAX_ADDRESS - start.length);
    expect(webAddress(longest)).toBe(longest);
    expect(webAddress(`${longest}a`)).toBeNull();
    // Each of these characters is sent as nine bytes.
    expect(webAddress(start + "가".repeat(MAX_ADDRESS / 8))).toBeNull();
  });

  it.each<[string, KeyboardEventInit, string | null]>([
    ["Tab", { key: "Tab", shiftKey: true }, "Shift+Tab"],
    ["Command as Control", { key: "a", metaKey: true }, "Control+a"],
    [
      "a Korean layout",
      { key: "ㅁ", code: "KeyA", ctrlKey: true },
      "Control+a",
    ],
    ["paste", { key: "v", ctrlKey: true }, null],
    ["AltGr", { key: "q", ctrlKey: true, altKey: true }, null],
    ["a letter", { key: "a" }, null],
  ])("maps %s", (_name, init, key) => {
    expect(pageKey(new KeyboardEvent("keydown", init))).toBe(key);
  });

  it.each<[string, KeyboardEventInit, ZoomStep | null]>([
    ["Command and plus", { key: "+", metaKey: true, shiftKey: true }, 1],
    ["Control and equals", { key: "=", ctrlKey: true }, 1],
    ["minus", { key: "-", metaKey: true }, -1],
    ["underscore", { key: "_", ctrlKey: true, shiftKey: true }, -1],
    ["zero", { key: "0", code: "Digit0", ctrlKey: true }, 0],
    ["the number pad", { key: "+", code: "NumpadAdd", ctrlKey: true }, 1],
    ["a French zero", { key: "à", code: "Digit0", ctrlKey: true }, 0],
    ["a Thai minus", { key: "ข", code: "Minus", ctrlKey: true }, -1],
    ["an input method", { key: "Process", code: "Equal", ctrlKey: true }, 1],
    ["a German letter", { key: "ß", code: "Minus", ctrlKey: true }, null],
    [
      "a shifted zero",
      { key: ")", code: "Digit0", ctrlKey: true, shiftKey: true },
      null,
    ],
    ["another digit", { key: "9", code: "Digit9", ctrlKey: true }, null],
    ["a plain minus", { key: "-", code: "Minus" }, null],
    ["a plain zero", { key: "0", code: "Digit0" }, null],
    ["AltGr", { key: "=", ctrlKey: true, altKey: true }, null],
  ])("reads the zoom of %s", (_name, init, step) => {
    expect(zoomKey(new KeyboardEvent("keydown", init))).toBe(step);
  });

  it("steps through the zooms and reads them off the picture", () => {
    const shown = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];
    for (const [index, percent] of shown.entries()) {
      expect(pictureZoom(Math.round(128_000 / percent))).toBe(percent);
      expect(pictureZoom(Math.round(153_600 / percent), 1536)).toBe(percent);
      expect(nextZoom(percent, 1)).toBe(shown[index + 1] ?? 200);
      expect(nextZoom(percent, -1)).toBe(shown[index - 1] ?? 50);
      expect(nextZoom(percent, 0)).toBe(100);
    }
  });

  it.each([
    { width: 500, height: 500, left: 10, top: 145, scale: 0.5 },
    { width: 1000, height: 250, left: 260, top: 20, scale: 0.5 },
    { width: 300, height: 800, left: 10, top: 345, scale: 0.3 },
  ])(
    "finds pixels of a centered picture in a $width × $height panel",
    ({ width, height, left, top, scale }) => {
      const box = { left: 10, top: 20, width, height };
      const picture = { width: 1000, height: 500 };
      const right = left + picture.width * scale;
      const bottom = top + picture.height * scale;
      expect(pagePoint(box, picture, left, top)).toEqual({ x: 0, y: 0 });
      expect(pagePoint(box, picture, right - 0.1, bottom - 0.1)).toEqual({
        x: 999,
        y: 499,
      });
      expect(pagePoint(box, picture, left - 0.1, top)).toBeNull();
      expect(pagePoint(box, picture, left, top - 0.1)).toBeNull();
      expect(pagePoint(box, picture, right, top)).toBeNull();
      expect(pagePoint(box, picture, left, bottom)).toBeNull();
    },
  );

  it("cuts long text within the limit without splitting a character", () => {
    const text = "a😀\r\n".repeat(2000);
    const parts = typedParts(text);
    expect(parts.join("")).toBe("a😀\n".repeat(2000));
    for (const part of parts) {
      expect(byteLength(part)).toBeLessThanOrEqual(MAX_TYPE_BYTES);
      // Refuses half a character.
      expect(() => encodeURIComponent(part)).not.toThrow();
    }
  });

  it("keeps text that needs escaping within one engine message", () => {
    for (const text of typedParts('"\\\n\t'.repeat(3000))) {
      expect(
        byteLength(JSON.stringify({ type: "type", text })),
      ).toBeLessThanOrEqual(16 * 1024);
    }
  });
});
