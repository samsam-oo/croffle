import { fromBinary } from "@bufbuild/protobuf";
import { vi } from "vitest";

import { RpcMediaOpenSchema } from "../generated/croffle/v1/rpc_pb";

/**
 * A test-only fixture label for a typed media target, not a network URL.
 * Decoding the actual first frame keeps view-switch tests resource-specific.
 */
export function mediaTarget(data: Uint8Array): string {
  const { stream } = fromBinary(RpcMediaOpenSchema, data);
  switch (stream.case) {
    case "screen":
      return `/api/nodes/${String(stream.value)}/screen`;
    case "browser": {
      const { node, bot } = stream.value;
      return node === 0n
        ? `/api/browser/${String(bot)}`
        : `/api/nodes/${String(node)}/browser/${String(bot)}`;
    }
    case "screenshots":
      return `/api/sessions/${String(stream.value)}/screenshots`;
    default:
      throw new Error("missing media target");
  }
}

/** The first bytes of a PNG, enough for the app to take it as one. */
export const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a] as const;

/**
 * The socket a chat gets its screenshots through. It reaches no network and
 * stays silent until the test drives it by hand.
 */
export class FakeSocket {
  /** Every one since `stubScreenshots`, oldest first. */
  static sockets: FakeSocket[] = [];

  binaryType = "blob";
  protocol = "";
  onopen: (() => void) | null = null;
  onmessage: ((message: { readonly data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  readonly sent: (string | Uint8Array<ArrayBuffer>)[] = [];
  closed = false;
  readonly url: string;
  readonly protocols: string | string[] | undefined;

  constructor(url: string, protocols?: string | string[]) {
    this.url = url;
    this.protocols = protocols;
    FakeSocket.sockets.push(this);
  }

  /** The socket opened last. */
  static latest(): FakeSocket {
    const socket = FakeSocket.sockets.at(-1);
    if (socket === undefined) {
      throw new Error("no socket");
    }
    return socket;
  }

  send(data: string | Uint8Array<ArrayBuffer>) {
    this.sent.push(data);
  }

  close() {
    this.closed = true;
  }

  receive(data: string | ArrayBuffer) {
    this.onmessage?.({ data });
  }

  /** The connection opens, and the engine accepts the device. */
  ready() {
    this.onopen?.();
    this.receive(Uint8Array.from("ready", (char) => char.charCodeAt(0)).buffer);
  }

  /**
   * The engine sends a screenshot of the action logged at `cursor`; `source`
   * is 0 for a computer, 1 for a browser.
   */
  picture(cursor: number, source = 0, image: ArrayLike<number> = PNG) {
    const data = new ArrayBuffer(9 + image.length);
    const header = new DataView(data);
    header.setBigInt64(0, BigInt(cursor));
    header.setUint8(8, source);
    new Uint8Array(data, 9).set(image);
    this.receive(data);
  }

  /** The engine or the network ends the connection. */
  end() {
    this.closed = true;
    this.onclose?.();
  }
}

/**
 * Gives each open chat a `FakeSocket` for its screenshots, for tests whose
 * engine is online with a key; every other socket stays as it is. Call it
 * before each test.
 */
export function stubScreenshots() {
  FakeSocket.sockets = [];
  vi.stubGlobal(
    "WebSocket",
    new Proxy(WebSocket, {
      construct(target, args: [url: string, protocols?: string | string[]]) {
        return new URL(args[0]).pathname === "/rpc/media" &&
          args[1] === "croffle.media.v1"
          ? new FakeSocket(...args)
          : new target(...args);
      },
    }),
  );
}
