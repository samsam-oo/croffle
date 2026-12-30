/** Domain values are structured protobuf on the shared authenticated RPC link. */
import { create, fromBinary, toBinary } from "@bufbuild/protobuf";

import {
  RpcInvokeSchema,
  RpcMethod,
  type RpcValue,
  RpcValueSchema,
} from "../../generated/croffle/v1/rpc_pb";
import { rpcFor, RpcError } from "./rpc";
import { RPC_CHUNK_BYTES } from "./rpcWire";

const MAX_INPUT_BYTES = 64 * 1024 * 1024;
const MAX_REPLY_BYTES = 128 * 1024 * 1024;
const MAX_DEPTH = 32;
const MAX_NODES = 1_000_000;
const MIN_INT64 = -(1n << 63n);
const MAX_INT64 = (1n << 63n) - 1n;
const MAX_UINT64 = (1n << 64n) - 1n;
const NUMBER = /-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?/y;
const METHODS = new Set<number>(Object.values(RpcMethod));

function invalid(): never {
  throw new RpcError("invalid");
}

function checkLimit(limit: number, maximum: number): void {
  if (!Number.isSafeInteger(limit) || limit < 0 || limit > maximum) invalid();
}

function varintSize(value: bigint): number {
  let size = 1;
  while (value >= 128n) {
    value >>= 7n;
    size++;
  }
  return size;
}

/** Every length-delimited field here has a one-byte tag. */
function delimitedSize(size: number): number {
  return 1 + varintSize(BigInt(size)) + size;
}

/** Validate Unicode rather than silently replacing lone UTF-16 surrogates. */
function utf8Size(value: string): number {
  let bytes = 0;
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i);
    if (code < 0x80) bytes++;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff) {
      const next = value.charCodeAt(++i);
      if (!(next >= 0xdc00 && next <= 0xdfff)) invalid();
      bytes += 4;
    } else {
      if (code >= 0xdc00 && code <= 0xdfff) invalid();
      bytes += 3;
    }
  }
  return bytes;
}

interface Parsed {
  value: RpcValue;
  size: number;
}

/** Parse tokens directly: JSON.parse would round int64 and reorder numeric keys. */
class ValueParser {
  #at = 0;
  #nodes = 0;
  readonly #raw: string;
  readonly #limit: number;

  constructor(raw: string, limit: number) {
    this.#raw = raw;
    this.#limit = limit;
  }

  parse(): RpcValue {
    const parsed = this.#value(0);
    this.#space();
    if (this.#at !== this.#raw.length) invalid();
    return parsed.value;
  }

  #space(): void {
    while (" \t\r\n".includes(this.#raw[this.#at] ?? "\0")) this.#at++;
  }

  #take(char: string): boolean {
    this.#space();
    if (this.#raw[this.#at] !== char) return false;
    this.#at++;
    return true;
  }

  #string(): string {
    this.#space();
    const start = this.#at;
    if (this.#raw[this.#at++] !== '"') invalid();
    while (this.#at < this.#raw.length) {
      const char = this.#raw[this.#at++];
      if (char === "\\") {
        // JSON.parse below checks the escape, including its four hex digits.
        this.#at++;
      } else if (char === '"') {
        const value: unknown = JSON.parse(this.#raw.slice(start, this.#at));
        if (typeof value !== "string") invalid();
        utf8Size(value);
        return value;
      }
    }
    return invalid();
  }

  #result(kind: RpcValue["kind"], size: number): Parsed {
    if (size > this.#limit) invalid();
    return { value: create(RpcValueSchema, { kind }), size };
  }

  #value(depth: number): Parsed {
    if (depth > MAX_DEPTH || ++this.#nodes > MAX_NODES) invalid();
    this.#space();
    const char = this.#raw[this.#at];
    if (char === '"') {
      const text = this.#string();
      return this.#result(
        { case: "text", value: text },
        delimitedSize(utf8Size(text)),
      );
    }
    if (this.#take("[")) {
      const items: RpcValue[] = [];
      let size = 0;
      if (!this.#take("]")) {
        do {
          const item = this.#value(depth + 1);
          size += delimitedSize(item.size);
          if (size > this.#limit) invalid();
          items.push(item.value);
        } while (this.#take(","));
        if (!this.#take("]")) invalid();
      }
      return this.#result(
        { case: "array", value: { $typeName: "croffle.v1.RpcArray", items } },
        delimitedSize(size),
      );
    }
    if (this.#take("{")) {
      const fields: {
        $typeName: "croffle.v1.RpcField";
        name: string;
        value: RpcValue;
      }[] = [];
      const names = new Set<string>();
      let size = 0;
      if (!this.#take("}")) {
        do {
          const name = this.#string();
          if (names.has(name) || !this.#take(":")) invalid();
          names.add(name);
          const item = this.#value(depth + 1);
          const fieldSize =
            (name === "" ? 0 : delimitedSize(utf8Size(name))) +
            delimitedSize(item.size);
          size += delimitedSize(fieldSize);
          if (size > this.#limit) invalid();
          fields.push({
            $typeName: "croffle.v1.RpcField",
            name,
            value: item.value,
          });
        } while (this.#take(","));
        if (!this.#take("}")) invalid();
      }
      return this.#result(
        {
          case: "object",
          value: { $typeName: "croffle.v1.RpcObject", fields },
        },
        delimitedSize(size),
      );
    }
    for (const token of ["null", "true", "false"] as const) {
      if (this.#raw.startsWith(token, this.#at)) {
        this.#at += token.length;
        return this.#result(
          token === "null"
            ? { case: "nullValue", value: true }
            : { case: "boolean", value: token === "true" },
          2,
        );
      }
    }
    NUMBER.lastIndex = this.#at;
    const match = NUMBER.exec(this.#raw);
    if (match === null) invalid();
    const token = match[0];
    this.#at = NUMBER.lastIndex;
    if (/[.eE]/.test(token) || token === "-0") {
      const real = Number(token);
      if (!Number.isFinite(real)) invalid();
      return this.#result({ case: "real", value: real }, 9);
    }
    if (token.length > 20) invalid();
    const integer = BigInt(token);
    if (integer < MIN_INT64 || integer > MAX_UINT64) invalid();
    return integer < 0n
      ? this.#result(
          { case: "integer", value: integer },
          1 + varintSize((-integer << 1n) - 1n),
        )
      : this.#result(
          { case: "unsigned", value: integer },
          1 + varintSize(integer),
        );
  }
}

/** Exact domain JSON -> canonical RpcValue, never UTF-8 JSON on the wire. */
export function encodeValue(
  raw: string,
  maxBytes = MAX_REPLY_BYTES,
): Uint8Array<ArrayBuffer> {
  try {
    checkLimit(maxBytes, MAX_REPLY_BYTES);
    if (utf8Size(raw) > MAX_REPLY_BYTES) invalid();
    const value = new ValueParser(raw, maxBytes).parse();
    return toBinary(RpcValueSchema, value);
  } catch (error) {
    if (error instanceof RpcError) throw error;
    return invalid();
  }
}

interface Output {
  parts: string[];
  bytes: number;
  nodes: number;
  limit: number;
}

function append(output: Output, part: string): void {
  output.bytes += utf8Size(part);
  if (output.bytes > output.limit) invalid();
  output.parts.push(part);
}

function writeValue(value: RpcValue, output: Output, depth: number): void {
  if (depth > MAX_DEPTH || ++output.nodes > MAX_NODES) invalid();
  const kind = value.kind;
  switch (kind.case) {
    case "nullValue":
      if (!kind.value) invalid();
      append(output, "null");
      break;
    case "boolean":
      append(output, kind.value ? "true" : "false");
      break;
    case "integer":
      if (kind.value >= 0n || kind.value < MIN_INT64) invalid();
      append(output, kind.value.toString());
      break;
    case "unsigned":
      if (kind.value < 0n || kind.value > MAX_UINT64) invalid();
      append(output, kind.value.toString());
      break;
    case "real": {
      if (!Number.isFinite(kind.value)) invalid();
      const number = Object.is(kind.value, -0) ? "-0.0" : kind.value.toString();
      append(output, /[.eE]/.test(number) ? number : `${number}.0`);
      break;
    }
    case "text":
      utf8Size(kind.value);
      append(output, JSON.stringify(kind.value));
      break;
    case "array": {
      append(output, "[");
      let index = 0;
      for (const item of kind.value.items) {
        if (index++ > 0) append(output, ",");
        writeValue(item, output, depth + 1);
      }
      append(output, "]");
      break;
    }
    case "object": {
      const names = new Set<string>();
      append(output, "{");
      for (const field of kind.value.fields) {
        utf8Size(field.name);
        if (names.has(field.name) || field.value === undefined) invalid();
        if (names.size > 0) append(output, ",");
        names.add(field.name);
        append(output, JSON.stringify(field.name));
        append(output, ":");
        writeValue(field.value, output, depth + 1);
      }
      append(output, "}");
      break;
    }
    default:
      invalid();
  }
}

/** Preserve field order and integer tokens for the existing domain validators. */
export function decodeValue(
  bytes: Uint8Array,
  maxBytes = MAX_REPLY_BYTES,
): string {
  try {
    checkLimit(maxBytes, MAX_REPLY_BYTES);
    if (bytes.length > maxBytes) invalid();
    const value = fromBinary(RpcValueSchema, bytes, {
      readUnknownFields: false,
    });
    const canonical = toBinary(RpcValueSchema, value);
    if (
      canonical.length !== bytes.length ||
      !canonical.every((byte, i) => byte === bytes[i])
    )
      invalid();
    const output: Output = {
      parts: [],
      bytes: 0,
      nodes: 0,
      limit: MAX_REPLY_BYTES,
    };
    writeValue(value, output, 0);
    return output.parts.join("");
  } catch (error) {
    if (error instanceof RpcError) throw error;
    return invalid();
  }
}

export interface InvokeOptions {
  target?: bigint;
  index?: number;
  scopes?: number;
  etag?: string;
  mime?: string;
  body?: string | Blob;
  maxBytes?: number;
  timeoutMs?: number;
  signal?: AbortSignal;
}

function arrayBufferBacked(
  value: Uint8Array,
): value is Uint8Array<ArrayBuffer> {
  return value.buffer instanceof ArrayBuffer;
}

export interface InvokeReply {
  status: number;
  raw: string;
  etag: string;
  browser: boolean;
  mime: string;
  bytes: Uint8Array<ArrayBuffer>;
}

/** Returns domain refusals unchanged; only transport and codec faults throw. */
export async function invoke(
  key: string,
  method: RpcMethod,
  options: InvokeOptions = {},
): Promise<InvokeReply> {
  const maxBytes = options.maxBytes ?? MAX_REPLY_BYTES;
  checkLimit(maxBytes, MAX_REPLY_BYTES);
  if (
    !Number.isInteger(method) ||
    method === RpcMethod.UNSPECIFIED ||
    !METHODS.has(method)
  )
    invalid();
  if (
    options.target !== undefined &&
    (options.target < 0n || options.target > MAX_INT64)
  )
    invalid();
  for (const value of [options.index, options.scopes]) {
    if (
      value !== undefined &&
      (!Number.isInteger(value) || value < 0 || value > 0xffffffff)
    )
      invalid();
  }
  if (options.signal?.aborted) throw new RpcError("cancelled");
  const body = options.body;
  const image = body instanceof Blob;
  if (
    (image && method !== RpcMethod.IMAGE_UPLOAD) ||
    (!image && method === RpcMethod.IMAGE_UPLOAD)
  )
    invalid();
  if (options.mime && method !== RpcMethod.IMAGE_UPLOAD) invalid();
  if (image && body.size > MAX_INPUT_BYTES) invalid();
  const data =
    typeof body === "string"
      ? encodeValue(body, MAX_INPUT_BYTES)
      : new Uint8Array(0);
  const size = image ? body.size : data.length;
  const inline =
    size <= RPC_CHUNK_BYTES
      ? image
        ? new Uint8Array(await body.arrayBuffer())
        : data
      : new Uint8Array(0);
  if (options.signal?.aborted) throw new RpcError("cancelled");
  const reply = await rpcFor(key).call(
    {
      case: "invoke",
      value: create(RpcInvokeSchema, {
        method,
        target: options.target ?? 0n,
        index: options.index ?? 0,
        scopes: options.scopes ?? 0,
        etag: options.etag ?? "",
        mime: options.mime ?? (image ? body.type : ""),
        size,
        data: inline,
      }),
      ...(size > RPC_CHUNK_BYTES
        ? { bytes: image ? body : new Blob([data]) }
        : {}),
    },
    {
      ...(options.timeoutMs === undefined
        ? {}
        : { timeoutMs: options.timeoutMs }),
      ...(options.signal === undefined ? {} : { signal: options.signal }),
      // Protobuf field/tag overhead may exceed the previous domain JSON bound.
      maxBytes: Math.min(MAX_REPLY_BYTES, 4 * maxBytes + 32),
    },
  );
  if (reply.case !== "reply") invalid();
  const value = reply.value;
  if (value.status === 304 && (value.size !== 0 || value.mime !== ""))
    invalid();
  if (
    !Number.isInteger(value.status) ||
    value.status < 100 ||
    value.status > 599 ||
    value.offset !== 0 ||
    value.size !== value.data.length ||
    value.size > Math.min(MAX_REPLY_BYTES, 4 * maxBytes + 32) ||
    value.cookie !== "" ||
    !arrayBufferBacked(value.data)
  )
    invalid();
  const raw =
    value.mime === "" && value.data.length !== 0 ? decodeValue(value.data) : "";
  if ((value.mime === "" ? utf8Size(raw) : value.data.length) > maxBytes)
    invalid();
  return {
    status: value.status,
    raw,
    etag: value.etag,
    browser: value.browser,
    mime: value.mime,
    bytes: value.data,
  };
}
