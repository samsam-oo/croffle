import { create, fromBinary, toBinary } from "@bufbuild/protobuf";

import { changed } from "../features/connection/changes";
import { decodeValue, encodeValue } from "../features/connection/domainRpc";
import {
  RpcFilesSchema,
  RpcFrameSchema,
  RpcMethod,
  type RpcFrame,
  type RpcInvoke,
} from "../generated/croffle/v1/rpc_pb";
import { domainFixture } from "./domainFixtures";
import { filesOf } from "./media";
import { messageAt } from "./rooms";

const CHUNK = 49_152;
const MUTATIONS = new Set<RpcMethod>(
  Object.entries(RpcMethod)
    .filter(([name]) => /_(?:SET|CHANGE)$/.test(name))
    .map(([, method]) => method),
);

/** An engine-shaped, memory-only socket used exclusively by the DEV preview. */
class FixtureSocket extends EventTarget {
  readonly protocol: string;
  readonly url: string;
  binaryType: BinaryType = "arraybuffer";
  bufferedAmount = 0;
  readyState: number = WebSocket.CONNECTING;
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent<ArrayBuffer>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  #fixture: typeof fetch;
  #key = "";
  #uploads = new Map<
    number,
    { meta: RpcInvoke; bytes: Uint8Array<ArrayBuffer>; offset: number }
  >();

  constructor(url: string, protocol: string, fixture: typeof fetch) {
    super();
    this.url = url;
    this.protocol = protocol;
    this.#fixture = fixture;
    queueMicrotask(() => {
      if (this.readyState !== WebSocket.CONNECTING) return;
      this.readyState = WebSocket.OPEN;
      const event = new Event("open");
      this.dispatchEvent(event);
      this.onopen?.(event);
    });
  }

  send(input: ArrayBuffer | ArrayBufferView | Blob | string): void {
    // Media frames deliberately receive no stream: the preview only shows its
    // static screen sample, never opens a real browser, screen or screenshot.
    if (
      this.protocol !== "croffle.rpc.v1" ||
      this.readyState !== WebSocket.OPEN
    )
      return;
    if (typeof input === "string" || input instanceof Blob)
      throw new Error("Expected binary RPC fixture frame");
    const bytes =
      input instanceof ArrayBuffer
        ? new Uint8Array(input)
        : new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
    const frame = fromBinary(RpcFrameSchema, bytes);
    void this.#receive(frame).catch(() => {
      this.#reply(frame.id, {
        case: "error",
        value: { $typeName: "croffle.v1.Error", code: "unavailable" },
      });
    });
  }

  close(): void {
    if (this.readyState === WebSocket.CLOSED) return;
    this.readyState = WebSocket.CLOSED;
    this.#uploads.clear();
    const event = new CloseEvent("close");
    this.dispatchEvent(event);
    this.onclose?.(event);
  }

  #reply(id: number, payload: RpcFrame["payload"]): void {
    const bytes = toBinary(
      RpcFrameSchema,
      create(RpcFrameSchema, { id, payload }),
    );
    queueMicrotask(() => {
      if (this.readyState !== WebSocket.OPEN) return;
      const event = new MessageEvent("message", {
        data: new Uint8Array(bytes).buffer,
      });
      this.dispatchEvent(event);
      this.onmessage?.(event);
    });
  }

  async #receive(frame: RpcFrame): Promise<void> {
    const { id, payload } = frame;
    switch (payload.case) {
      case "authenticate":
        this.#key = payload.value.key;
        this.#reply(0, {
          case: "ready",
          value: { $typeName: "croffle.v1.RpcReady", deviceId: 1n },
        });
        break;
      case "ping":
        this.#reply(0, payload);
        break;
      case "cancel":
        this.#uploads.delete(id);
        break;
      case "invoke": {
        const meta = payload.value;
        if (meta.size > 64 * 1024 * 1024)
          throw new Error("Fixture input too large");
        if (meta.size > CHUNK) {
          this.#uploads.set(id, {
            meta,
            bytes: new Uint8Array(meta.size),
            offset: 0,
          });
          this.#reply(id, {
            case: "credit",
            value: { $typeName: "croffle.v1.RpcCredit", offset: 0 },
          });
        } else {
          await this.#invoke(id, meta, meta.data);
        }
        break;
      }
      case "chunk": {
        const pending = this.#uploads.get(id);
        if (
          payload.value.offset !== pending?.offset ||
          payload.value.data.length !==
            Math.min(CHUNK, pending.bytes.length - pending.offset)
        )
          throw new Error("Invalid fixture chunk");
        pending.bytes.set(payload.value.data, pending.offset);
        pending.offset += payload.value.data.length;
        if (pending.offset === pending.bytes.length) {
          this.#uploads.delete(id);
          await this.#invoke(id, pending.meta, pending.bytes);
        } else {
          this.#reply(id, {
            case: "credit",
            value: {
              $typeName: "croffle.v1.RpcCredit",
              offset: pending.offset,
            },
          });
        }
        break;
      }
      case "listFiles": {
        const event = messageAt(payload.value.cursor);
        if (event === undefined) throw new Error("No such fixture message");
        const files = filesOf(event);
        this.#reply(
          id,
          files.length < event.fileCount
            ? {
                case: "error",
                value: { $typeName: "croffle.v1.Error", code: "conflict" },
              }
            : { case: "files", value: create(RpcFilesSchema, { files }) },
        );
        break;
      }
      default:
        this.#reply(id, {
          case: "error",
          value: { $typeName: "croffle.v1.Error", code: "unavailable" },
        });
    }
  }

  async #invoke(id: number, meta: RpcInvoke, bytes: Uint8Array): Promise<void> {
    const { verb, path, body } = domainFixture(meta.method, {
      target: meta.target,
      index: meta.index,
      ...(bytes.length === 0
        ? {}
        : {
            body:
              meta.mime !== ""
                ? new Blob([new Uint8Array(bytes)], { type: meta.mime })
                : decodeValue(bytes),
          }),
    });
    const response = await this.#fixture(path, {
      method: verb,
      ...(body === undefined ? {} : { body }),
    });
    // These fixture mutations invalidate other mounted settings views just as
    // engine push does. Reads (including POST-shaped fixture reads) never loop.
    if (response.ok && MUTATIONS.has(meta.method)) {
      changed(this.#key, []);
    }
    const mime = response.headers.get("Content-Type")?.split(";")[0] ?? "";
    const binary =
      mime.startsWith("image/") || mime === "application/octet-stream";
    const raw = binary ? "" : await response.text();
    const data = binary
      ? new Uint8Array(await response.arrayBuffer())
      : raw === ""
        ? new Uint8Array()
        : encodeValue(raw);
    for (
      let offset = 0;
      offset < data.length || offset === 0;
      offset += CHUNK
    ) {
      this.#reply(id, {
        case: "reply",
        value: {
          $typeName: "croffle.v1.RpcReply",
          status: response.status,
          etag: response.headers.get("ETag") ?? "",
          browser: false,
          cookie: "",
          mime: binary ? mime : "",
          size: data.length,
          offset,
          data: data.subarray(offset, offset + CHUNK),
        },
      });
    }
  }
}

/** No network-capable WebSocket survives inside the DEV preview frame. */
export function installFixtureRpc(fixture: typeof fetch): void {
  const NativeSocket = window.WebSocket;
  window.WebSocket = new Proxy(NativeSocket, {
    construct(
      _target,
      args: [url: string | URL, protocols?: string | string[]],
    ) {
      const protocol =
        typeof args[1] === "string" ? args[1] : (args[1]?.[0] ?? "");
      return new FixtureSocket(String(args[0]), protocol, fixture);
    },
  });
}
