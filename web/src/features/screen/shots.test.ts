import { fromBinary } from "@bufbuild/protobuf";
import { act, fireEvent, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { RpcMediaOpenSchema } from "../../generated/croffle/v1/rpc_pb";
import { FakeSocket, PNG, stubScreenshots } from "../../test/socket";
import type { Engine } from "../connection";
import {
  CONNECT_TIMEOUT_MS,
  MAX_ATTEMPTS,
  MAX_SHOTS,
  RETRY_BASE_MS,
  STEADY_MS,
  useScreenshots,
} from "./shots";

/** Not a real key; only used to prove it stays out of URLs. */
const KEY = "0123456789abcdef".repeat(4);
const JPEG = [0xff, 0xd8, 0xff, 0xe0];
/** Longer than any wait between two attempts. */
const LONG_MS = 10 * 60_000;

const ENGINE: Engine = {
  status: "online",
  error: null,
  deviceId: 7n,
  key: KEY,
  bots: [],
  nodes: [],
  defaultBrowser: false,
  devices: [],
  events: [],
  log: 1,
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

interface Props {
  readonly engine: Engine;
  readonly sessionId: bigint;
}

function open(engine: Partial<Engine> = {}, sessionId = 11n) {
  let props: Props = { engine: { ...ENGINE, ...engine }, sessionId };
  const view = renderHook(
    (given: Props) => useScreenshots(given.engine, given.sessionId),
    {
      initialProps: props,
    },
  );
  return {
    cursors: () => view.result.current.map(({ cursor }) => Number(cursor)),
    shots: () => view.result.current,
    change: (engine: Partial<Engine>, sessionId = props.sessionId) => {
      props = { engine: { ...props.engine, ...engine }, sessionId };
      view.rerender(props);
    },
    leave: view.unmount,
  };
}

const wait = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

function show(state: DocumentVisibilityState) {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  fireEvent(document, new Event("visibilitychange"));
}

beforeEach(stubScreenshots);

describe("useScreenshots", () => {
  it("opens an exact int64 chat target and shows each picture under its event", async () => {
    const sessionId = 9_007_199_254_740_993n;
    const chat = open({}, sessionId);
    const socket = FakeSocket.latest();
    expect(socket.url).toBe(`ws://${window.location.host}/rpc/media`);
    expect(socket.protocols).toBe("croffle.media.v1");
    expect(socket.binaryType).toBe("arraybuffer");
    socket.ready();
    expect(
      socket.sent.map((data) =>
        typeof data === "string" ? data : fromBinary(RpcMediaOpenSchema, data),
      ),
    ).toMatchObject([
      { key: KEY, stream: { case: "screenshots", value: sessionId } },
    ]);

    socket.picture(21, 1, JPEG);
    socket.picture(20, 0, PNG);
    await waitFor(() => {
      expect(chat.shots()).toEqual([
        {
          cursor: 20n,
          title: "Computer",
          url: `data:image/png;base64,${btoa(String.fromCharCode(...PNG))}`,
        },
        {
          cursor: 21n,
          title: "Browser",
          url: `data:image/jpeg;base64,${btoa(String.fromCharCode(...JPEG))}`,
        },
      ]);
    });
    expect(socket.sent).toHaveLength(1);
    expect(FakeSocket.sockets).toHaveLength(1);
  });

  it("keeps only the newest pictures", async () => {
    const chat = open();
    const socket = FakeSocket.latest();
    socket.ready();
    for (let cursor = 1; cursor <= MAX_SHOTS + 2; cursor += 1) {
      socket.picture(cursor);
    }
    await waitFor(() => {
      expect(chat.cursors().at(-1)).toBe(MAX_SHOTS + 2);
    });
    expect(chat.cursors()).toHaveLength(MAX_SHOTS);
    expect(chat.cursors()[0]).toBe(3);
  });

  it.each<[string, Partial<Engine>, bigint]>([
    ["offline", { status: "offline" }, 11n],
    ["unpaired", { key: "" }, 11n],
    ["a chat not created yet", {}, 0n],
  ])("opens no connection while %s", (_, engine, sessionId) => {
    open(engine, sessionId);
    expect(FakeSocket.sockets).toHaveLength(0);
  });

  it.each<[string, (socket: FakeSocket) => void]>([
    [
      "text",
      (socket) => {
        socket.receive("picture");
      },
    ],
    [
      "a message cut short",
      (socket) => {
        socket.receive(new ArrayBuffer(8));
      },
    ],
    [
      "no event",
      (socket) => {
        socket.picture(0);
      },
    ],
    [
      "an unknown source",
      (socket) => {
        socket.picture(5, 2);
      },
    ],
    [
      "another file type",
      (socket) => {
        socket.picture(5, 0, [0x3c, 0x73, 0x76, 0x67]);
      },
    ],
    [
      "a picture too large",
      (socket) => {
        const image = new Uint8Array(4 * 1024 * 1024 + 1);
        image.set(PNG);
        socket.picture(5, 0, image);
      },
    ],
  ])("hangs up for good on %s", async (_, send) => {
    vi.useFakeTimers();
    try {
      const chat = open();
      const socket = FakeSocket.latest();
      socket.ready();
      send(socket);
      expect(socket.closed).toBe(true);
      await wait(LONG_MS);
      expect(FakeSocket.sockets).toHaveLength(1);
      expect(chat.shots()).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it.each<[string, Partial<Engine>, bigint]>([
    ["chat", {}, 12n],
    ["device", { key: "ab".repeat(32) }, 11n],
    ["event log", { log: 2 }, 11n],
  ])(
    "starts over with another %s, without a late picture",
    async (_, engine, sessionId) => {
      const chat = open();
      const before = FakeSocket.latest();
      before.ready();
      before.picture(20);
      await waitFor(() => {
        expect(chat.cursors()).toEqual([20]);
      });

      before.picture(21);
      chat.change(engine, sessionId);
      expect(chat.shots()).toEqual([]);
      expect(before.closed).toBe(true);
      const after = FakeSocket.latest();
      expect(after).not.toBe(before);
      after.ready();
      after.picture(30);
      await waitFor(() => {
        expect(chat.cursors()).toEqual([30]);
      });
    },
  );

  it("disconnects while the page is hidden and keeps what it has", async () => {
    const chat = open();
    const before = FakeSocket.latest();
    before.ready();
    before.picture(20);
    await waitFor(() => {
      expect(chat.cursors()).toEqual([20]);
    });

    show("hidden");
    expect(before.closed).toBe(true);
    expect(FakeSocket.sockets).toHaveLength(1);
    expect(chat.cursors()).toEqual([20]);

    show("visible");
    const after = FakeSocket.latest();
    expect(after).not.toBe(before);
    after.ready();
    after.picture(22);
    await waitFor(() => {
      expect(chat.cursors()).toEqual([20, 22]);
    });
  });

  it("waits for the page to be shown before it connects", () => {
    show("hidden");
    open();
    expect(FakeSocket.sockets).toHaveLength(0);
    show("visible");
    expect(FakeSocket.sockets).toHaveLength(1);
  });

  it("gives up on an engine without the socket until it reconnects", async () => {
    vi.useFakeTimers();
    try {
      const chat = open();
      for (let attempt = 1; attempt <= MAX_ATTEMPTS; attempt += 1) {
        expect(FakeSocket.sockets).toHaveLength(attempt);
        // Refused at once, or never answered.
        if (attempt === 1) {
          FakeSocket.latest().end();
        } else {
          await wait(CONNECT_TIMEOUT_MS);
          expect(FakeSocket.latest().closed).toBe(true);
        }
        await wait(RETRY_BASE_MS * 2 ** (attempt - 1));
      }
      await wait(LONG_MS);
      expect(FakeSocket.sockets).toHaveLength(MAX_ATTEMPTS);

      chat.change({ status: "offline" });
      chat.change({ status: "online" });
      expect(FakeSocket.sockets).toHaveLength(MAX_ATTEMPTS + 1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("reconnects whenever a steady connection is lost, and never after leaving", async () => {
    vi.useFakeTimers();
    try {
      const chat = open();
      for (let lost = 1; lost <= MAX_ATTEMPTS + 1; lost += 1) {
        FakeSocket.latest().ready();
        await wait(STEADY_MS);
        FakeSocket.latest().end();
        expect(FakeSocket.sockets).toHaveLength(lost);
        await wait(RETRY_BASE_MS);
        expect(FakeSocket.sockets).toHaveLength(lost + 1);
      }

      const last = FakeSocket.latest();
      last.end();
      chat.leave();
      await wait(LONG_MS);
      expect(FakeSocket.latest()).toBe(last);
    } finally {
      vi.useRealTimers();
    }
  });
});
