import { create, fromBinary, toBinary } from "@bufbuild/protobuf";

import type { Event } from "../../generated/croffle/v1/envelope_pb";
import {
  type RpcFrame,
  RpcFrameSchema,
} from "../../generated/croffle/v1/rpc_pb";
import {
  MAX_TIME_MS,
  isFileCount,
  isImageCount,
  isKey,
  isReplyTo,
} from "./protocol";

export const RPC_PROTOCOL = "croffle.rpc.v1";
export const RPC_MAX_BYTES = 65_536;
export const RPC_CHUNK_BYTES = 49_152;
const CODE = /^[a-z][a-z0-9_]{0,63}$/;

function validEvent(event: Event): boolean {
  return (
    event.cursor > 0n &&
    CODE.test(event.kind) &&
    event.botId >= 0n &&
    event.sessionId >= 0n &&
    event.approvalId >= 0n &&
    event.callId >= 0n &&
    event.actorId > 0n &&
    event.createdAtMs >= 0n &&
    event.createdAtMs <= MAX_TIME_MS &&
    isImageCount(event.kind, event.imageCount) &&
    isFileCount(event.kind, event.imageCount, event.fileCount) &&
    isReplyTo(event.kind, event.replyTo)
  );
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
    const payload = frame.payload;
    switch (payload.case) {
      case undefined:
        return null;
      case "event":
        if (!validEvent(payload.value)) return null;
        break;
      case "authenticate":
        if (!isKey(payload.value.key) || payload.value.cursor < 0n) return null;
        break;
      case "error":
        if (!CODE.test(payload.value.code)) return null;
        break;
    }
    return frame;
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
