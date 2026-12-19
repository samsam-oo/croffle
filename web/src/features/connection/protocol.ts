/**
 * croffle.v1 client frames: bounded encoding and validated decoding of the
 * binary envelopes on `/ws` (ADR 0016 item 5), and pairing input parsing.
 */
import { create, fromBinary, toBinary } from "@bufbuild/protobuf";

import {
  AuthenticateSchema,
  DecideSchema,
  type Envelope,
  EnvelopeSchema,
  PingSchema,
  SendChatSchema,
} from "../../generated/croffle/v1/envelope_pb";

/** WebSocket subprotocol of the event stream. */
export const PROTOCOL = "croffle.v1";
/** Largest envelope either side may send. */
export const MAX_FRAME_BYTES = 64 * 1024;
/** Largest chat text in UTF-8 bytes. */
export const MAX_TEXT_BYTES = 16384;

const KEY = /^[0-9a-f]{1,128}$/;
const TOKEN = /^[0-9a-f]{64}$/i;
const CODE = /^[a-z][a-z0-9_]{0,63}$/;
const FRAGMENT = "#pair=";

const encoder = new TextEncoder();

/** A decoded engine frame; never empty. */
export type Payload = Exclude<Envelope["payload"], { case: undefined }>;

/** Whether `key` has the shape of a device key. */
export function isKey(key: string): boolean {
  return KEY.test(key);
}

/** Whether `text` may be sent as chat: non-empty, bounded, no NUL. */
export function isChatText(text: string): boolean {
  return (
    text.trim() !== "" &&
    !text.includes("\0") &&
    encoder.encode(text).length <= MAX_TEXT_BYTES
  );
}

function encode(payload: Envelope["payload"]): Uint8Array<ArrayBuffer> {
  const bytes = toBinary(EnvelopeSchema, create(EnvelopeSchema, { payload }));
  return new Uint8Array(bytes);
}

export function authenticateFrame(key: string, cursor: bigint) {
  return encode({
    case: "authenticate",
    value: create(AuthenticateSchema, { key, cursor }),
  });
}

export function sendChatFrame(sessionId: bigint, text: string) {
  return encode({
    case: "sendChat",
    value: create(SendChatSchema, { sessionId, text }),
  });
}

export function decideFrame(approvalId: bigint, approve: boolean) {
  return encode({
    case: "decide",
    value: create(DecideSchema, { approvalId, approve }),
  });
}

export function pingFrame(nonce: bigint) {
  return encode({
    case: "ping",
    value: create(PingSchema, { nonce }),
  });
}

/**
 * Decodes one engine frame, or null when it is oversized, malformed, empty,
 * or breaks the field rules of the schema.
 */
export function decode(bytes: Uint8Array): Payload | null {
  if (bytes.length > MAX_FRAME_BYTES) {
    return null;
  }
  let envelope: Envelope;
  try {
    envelope = fromBinary(EnvelopeSchema, bytes, { readUnknownFields: false });
  } catch {
    return null;
  }
  const payload = envelope.payload;
  return payload.case !== undefined && valid(payload) ? payload : null;
}

function valid(payload: Payload): boolean {
  switch (payload.case) {
    case "event": {
      const event = payload.value;
      return (
        event.cursor > 0n &&
        CODE.test(event.kind) &&
        event.botId >= 0n &&
        event.sessionId >= 0n &&
        event.approvalId >= 0n &&
        event.actorId > 0n
      );
    }
    case "ready":
      return payload.value.deviceId > 0n && payload.value.cursor >= 0n;
    case "delta":
      return payload.value.sessionId > 0n && payload.value.text !== "";
    case "error":
      return CODE.test(payload.value.code);
    case "ping":
      return true;
    default:
      return false;
  }
}

export type PairingInput = { token: string } | { error: string };

/**
 * The pairing token in `input`: a bare 64-hex token or a link on `origin`
 * with a `#pair=` fragment. Links to any other origin are refused.
 */
export function pairingToken(input: string, origin: string): PairingInput {
  const value = input.trim();
  if (TOKEN.test(value)) {
    return { token: value.toLowerCase() };
  }
  const url = URL.parse(value);
  if (url === null) {
    return { error: "Paste the pairing link or its 64-character token." };
  }
  if (url.origin !== origin) {
    return {
      error:
        "This link is for a different engine address. Open it on that address.",
    };
  }
  const token = url.hash.startsWith(FRAGMENT)
    ? url.hash.slice(FRAGMENT.length)
    : "";
  return TOKEN.test(token)
    ? { token: token.toLowerCase() }
    : { error: "This link has no valid pairing token." };
}

/**
 * Removes a `#pair=` fragment from the address bar, keeping path and query,
 * and returns its value. Call once before the first render.
 */
export function takePairingFragment(): string | null {
  const { hash, pathname, search } = window.location;
  if (!hash.startsWith(FRAGMENT)) {
    return null;
  }
  window.history.replaceState(window.history.state, "", pathname + search);
  return hash.slice(FRAGMENT.length);
}
