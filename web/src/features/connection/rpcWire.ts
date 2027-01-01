import { create, fromBinary, toBinary } from "@bufbuild/protobuf";

import type { Event } from "../../generated/croffle/v1/envelope_pb";
import {
  type RpcFrame,
  RpcFrameSchema,
  RpcMethod,
} from "../../generated/croffle/v1/rpc_pb";
import { validChatReactions } from "./chatReactions";
import {
  MAX_TIME_MS,
  isFileCount,
  isImageCount,
  isKey,
  isPost,
  isReplyTo,
} from "./protocol";

export const RPC_PROTOCOL = "croffle.rpc.v1";
export const RPC_MAX_BYTES = 65_536;
export const RPC_CHUNK_BYTES = 49_152;
export const RPC_MAX_INPUT_BYTES = 64 * 1024 * 1024;
export const RPC_MAX_REPLY_BYTES = 128 * 1024 * 1024;
const CODE = /^[a-z][a-z0-9_]{0,63}$/;
const METHODS = new Set<RpcMethod>(
  Object.values(RpcMethod).filter((method) => method > 0),
);
const PRINTABLE = /^[\x20-\x7e]*$/u;

/** A newer engine may invalidate resources this client does not watch. */
export function knownMethods(methods: RpcMethod[]): RpcMethod[] {
  return methods.every((method) => METHODS.has(method))
    ? methods
    : methods.filter((method) => METHODS.has(method));
}

function validEvent(event: Event): boolean {
  return (
    event.cursor > 0n &&
    CODE.test(event.kind) &&
    event.botId >= 0n &&
    event.sessionId >= 0n &&
    event.approvalId >= 0n &&
    event.callId >= 0n &&
    isPost(event) &&
    validChatReactions(event) &&
    event.createdAtMs >= 0n &&
    event.createdAtMs <= MAX_TIME_MS &&
    isImageCount(event.kind, event.imageCount) &&
    isFileCount(event.kind, event.imageCount, event.fileCount) &&
    isReplyTo(event.kind, event.replyTo)
  );
}

function validFrame(frame: RpcFrame): boolean {
  const payload = frame.payload;
  switch (payload.case) {
    case undefined:
      return false;
    case "authenticate":
    case "ready":
    case "ping":
      if (frame.id !== 0 || frame.timeoutMs !== 0) return false;
      break;
    case "error":
      if (frame.timeoutMs !== 0) return false;
      break;
    case "subscribe":
    case "markRead":
    case "upload":
    case "listFiles":
    case "download":
    case "invoke":
    case "sendChat":
    case "decide":
      if (frame.id === 0 || frame.timeoutMs < 1 || frame.timeoutMs > 180_000)
        return false;
      break;
    default:
      if (frame.id === 0 || frame.timeoutMs !== 0) return false;
  }
  switch (payload.case) {
    case "event":
      return validEvent(payload.value);
    case "authenticate":
      return isKey(payload.value.key) && payload.value.cursor === 0n;
    case "ready":
      return payload.value.deviceId > 0n;
    case "error":
      return CODE.test(payload.value.code);
    case "subscribe":
      return payload.value.after >= 0n;
    case "subscribed":
      return (
        payload.value.through >= 0n &&
        (payload.value.ready === undefined ||
          (payload.value.ready.deviceId > 0n &&
            payload.value.ready.cursor >= 0n))
      );
    case "invoke": {
      const value = payload.value;
      return (
        METHODS.has(value.method) &&
        value.target >= 0n &&
        value.port <= 65_535 &&
        value.size <= RPC_MAX_INPUT_BYTES &&
        (value.size <= RPC_CHUNK_BYTES
          ? value.data.length === value.size
          : value.data.length === 0) &&
        value.etag.length <= 4_096 &&
        PRINTABLE.test(value.etag) &&
        value.cookie.length <= 4_096 &&
        PRINTABLE.test(value.cookie) &&
        value.mime.length <= 128 &&
        PRINTABLE.test(value.mime)
      );
    }
    case "reply": {
      const value = payload.value;
      return (
        value.status >= 100 &&
        value.status <= 599 &&
        value.size <= RPC_MAX_REPLY_BYTES &&
        value.offset <= value.size &&
        (value.size === 0 || value.offset < value.size) &&
        value.data.length ===
          Math.min(RPC_CHUNK_BYTES, value.size - value.offset) &&
        (value.status !== 304 || value.size === 0) &&
        value.etag.length <= 4_096 &&
        PRINTABLE.test(value.etag) &&
        value.cookie.length <= 4_096 &&
        PRINTABLE.test(value.cookie) &&
        value.mime.length <= 128 &&
        PRINTABLE.test(value.mime)
      );
    }
    case "roomSignal":
      return payload.value.json !== "";
    case "changed":
      return (
        payload.value.methods.every((method) => method > 0) &&
        new Set(payload.value.methods).size === payload.value.methods.length
      );
    default:
      return true;
  }
}

/** Structural validation mirrors croffle-proto; method semantics are separate. */
export function decodeRpc(bytes: Uint8Array): RpcFrame | null {
  if (bytes.byteLength > RPC_MAX_BYTES) return null;
  try {
    const frame = fromBinary(RpcFrameSchema, bytes, {
      readUnknownFields: false,
    });
    const canonical = toBinary(RpcFrameSchema, frame);
    if (
      canonical.length !== bytes.length ||
      !canonical.every((byte, index) => byte === bytes[index])
    ) {
      return null;
    }
    return validFrame(frame) ? frame : null;
  } catch {
    return null;
  }
}

export function encodeRpc(
  id: number,
  timeoutMs: number,
  payload: RpcFrame["payload"],
): Uint8Array<ArrayBuffer> {
  const bytes = toBinary(
    RpcFrameSchema,
    create(RpcFrameSchema, { id, timeoutMs, payload }),
  );
  if (bytes.length > RPC_MAX_BYTES) throw new RangeError("RPC frame too large");
  return new Uint8Array(bytes);
}
