import { EventEmitter } from "node:events";
import {
  createRequire,
  registerHooks,
  stripTypeScriptTypes,
} from "node:module";
import { WebSocket } from "ws";

// Node runs these scripts without a bundler; protoc's TS imports omit suffixes.
const generated = new URL("../src/generated/", import.meta.url).href;
registerHooks({
  load(url, context, nextLoad) {
    const loaded = nextLoad(url, context);
    if (!url.startsWith(generated) || !url.endsWith(".ts")) return loaded;
    // Protobuf enums need transformation, not Node's default strip-only mode.
    const source =
      typeof loaded.source === "string"
        ? loaded.source
        : Buffer.from(loaded.source).toString("utf8");
    return {
      ...loaded,
      format: "module",
      source: stripTypeScriptTypes(source, {
        mode: "transform",
        sourceUrl: url,
      }),
    };
  },
  resolve(specifier, context, nextResolve) {
    if (
      context.parentURL?.startsWith(generated) &&
      specifier.startsWith(".") &&
      !/\.[a-z]+$/i.test(specifier)
    ) {
      return nextResolve(`${specifier}.ts`, context);
    }
    return nextResolve(specifier, context);
  },
});
const require = createRequire(new URL("../package.json", import.meta.url));
const { create, fromBinary, toBinary } = require("@bufbuild/protobuf");
const { RpcFrameSchema, RpcValueSchema, RpcMediaOpenSchema, RpcMethod } =
  await import("../src/generated/croffle/v1/rpc_pb.ts");
export { RpcMethod };
const CHUNK = 49152;
const MAX_REPLY = 128 * 1024 * 1024;

export function encodeFrame(frame) {
  const bytes = toBinary(RpcFrameSchema, create(RpcFrameSchema, frame));
  if (bytes.length > 65536) throw new Error("RPC frame too large");
  return bytes;
}
function canonical(schema, bytes) {
  if (typeof bytes === "string" || bytes.length > 65536)
    throw new Error("Invalid protobuf frame");
  const message = fromBinary(schema, bytes, { readUnknownFields: false });
  const encoded = toBinary(schema, message);
  if (
    encoded.length !== bytes.length ||
    !encoded.every((byte, index) => byte === bytes[index])
  ) {
    throw new Error("Noncanonical protobuf frame");
  }
  return message;
}
export function decodeFrame(bytes) {
  const frame = canonical(RpcFrameSchema, bytes);
  if (frame.payload.case === undefined) throw new Error("Missing RPC payload");
  return frame;
}
export function decodeMedia(bytes) {
  return canonical(RpcMediaOpenSchema, bytes);
}

function value(input) {
  let kind;
  if (input === null) kind = { case: "nullValue", value: true };
  else if (typeof input === "boolean") kind = { case: "boolean", value: input };
  else if (typeof input === "string") kind = { case: "text", value: input };
  else if (typeof input === "bigint" || Number.isSafeInteger(input)) {
    const integer = BigInt(input);
    kind = { case: integer < 0n ? "integer" : "unsigned", value: integer };
  } else if (
    typeof input === "number" &&
    Number.isFinite(input) &&
    !Number.isInteger(input)
  )
    kind = { case: "real", value: input };
  else if (Array.isArray(input))
    kind = { case: "array", value: { items: input.map(value) } };
  else if (input && typeof input === "object")
    kind = {
      case: "object",
      value: {
        fields: Object.entries(input).map(([name, item]) => ({
          name,
          value: value(item),
        })),
      },
    };
  else throw new Error("Invalid RPC value");
  return create(RpcValueSchema, { kind });
}
export function encodeValue(input) {
  return toBinary(RpcValueSchema, value(input));
}
function plain(message) {
  const { kind } = message;
  switch (kind.case) {
    case "nullValue":
      if (!kind.value) throw new Error("Invalid RPC null");
      return null;
    case "boolean":
    case "text":
      return kind.value;
    case "integer":
    case "unsigned": {
      const number = Number(kind.value);
      return Number.isSafeInteger(number) ? number : kind.value;
    }
    case "real":
      if (!Number.isFinite(kind.value)) throw new Error("Invalid RPC number");
      return kind.value;
    case "array":
      return kind.value.items.map(plain);
    case "object": {
      const object = {};
      for (const field of kind.value.fields) {
        if (Object.hasOwn(object, field.name) || !field.value)
          throw new Error("Invalid RPC field");
        Object.defineProperty(object, field.name, {
          value: plain(field.value),
          enumerable: true,
          writable: true,
          configurable: true,
        });
      }
      return object;
    }
    default:
      throw new Error("Missing RPC value");
  }
}
export function decodeValue(bytes) {
  return plain(fromBinary(RpcValueSchema, bytes));
}

function replyCollector() {
  let metadata;
  let bytes;
  let offset = 0;
  return (reply) => {
    if (reply.status < 100 || reply.status > 599)
      throw new Error("Invalid RPC status");
    const current = [
      reply.status,
      reply.etag,
      reply.browser,
      reply.mime,
      reply.cookie,
      reply.size,
    ];
    if (!metadata) {
      if (reply.size > MAX_REPLY) throw new Error("RPC reply too large");
      metadata = current;
      bytes = new Uint8Array(reply.size);
    }
    if (
      current.some((item, index) => item !== metadata[index]) ||
      reply.offset !== offset ||
      reply.data.length !== Math.min(CHUNK, reply.size - offset)
    ) {
      throw new Error("Inconsistent RPC reply");
    }
    bytes.set(reply.data, offset);
    offset += reply.data.length;
    if (offset !== reply.size) return null;
    return {
      status: reply.status,
      body: bytes.length && reply.mime === "" ? decodeValue(bytes) : null,
    };
  };
}

/**
 * One real authenticated call, on the node or device `target` if the method
 * takes one; never replay a sent mutation.
 */
export async function callRpc(origin, key, method, body, target = 0) {
  const input = body === undefined ? new Uint8Array() : encodeValue(body);
  if (input.length > 64 * 1024 * 1024) throw new Error("RPC input too large");
  const socket = new WebSocket(
    `${origin.replace(/^http/, "ws")}/rpc`,
    "croffle.rpc.v1",
  );
  const collect = replyCollector();
  let ready = false;
  let sent = 0;
  try {
    return await new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error("RPC deadline expired")),
        180000,
      );
      const finish = (error, answer) => {
        clearTimeout(timer);
        if (error) reject(error);
        else resolve(answer);
      };
      socket.on("error", () => finish(new Error("RPC connection failed")));
      socket.on("close", () => finish(new Error("RPC connection closed")));
      socket.on("open", () =>
        socket.send(
          encodeFrame({ payload: { case: "authenticate", value: { key } } }),
        ),
      );
      socket.on("message", (bytes, binary) => {
        try {
          if (!binary) throw new Error("RPC text frame");
          const frame = decodeFrame(bytes);
          if (frame.id === 0 && frame.payload.case === "ready") {
            if (ready || frame.payload.value.deviceId <= 0n)
              throw new Error("Invalid RPC ready");
            ready = true;
            socket.send(
              encodeFrame({
                id: 1,
                timeoutMs: 180000,
                payload: {
                  case: "invoke",
                  value: {
                    method,
                    target: BigInt(target),
                    size: input.length,
                    data: input.length <= CHUNK ? input : new Uint8Array(),
                  },
                },
              }),
            );
          } else if (frame.payload.case === "error") {
            throw new Error(`RPC refused (${frame.payload.value.code})`);
          } else if (frame.id === 1 && frame.payload.case === "credit") {
            const offset = frame.payload.value.offset;
            if (
              !ready ||
              input.length <= CHUNK ||
              offset !== sent ||
              offset >= input.length
            )
              throw new Error("Invalid RPC credit");
            const data = input.subarray(offset, offset + CHUNK);
            sent += data.length;
            socket.send(
              encodeFrame({
                id: 1,
                payload: { case: "chunk", value: { offset, data } },
              }),
            );
          } else if (frame.id === 1 && frame.payload.case === "reply") {
            if (!ready) throw new Error("RPC reply before authentication");
            const answer = collect(frame.payload.value);
            if (answer) finish(null, answer);
          } else if (frame.id === 0 && frame.payload.case === "ping") {
            socket.send(encodeFrame(frame));
          } else throw new Error("Unexpected RPC reply");
        } catch {
          finish(new Error("Invalid or refused RPC exchange"));
        }
      });
    });
  } finally {
    socket.terminate();
  }
}

const contexts = new WeakMap();
/**
 * Observe native RPC sockets and override only explicitly staged typed calls.
 * Playwright's routeWebSocket replaces *every* socket, including unhandled
 * media, with a mock subclass incompatible with noVNC's channel inspection.
 */
export async function observeRpc(context) {
  const state = { events: new EventEmitter(), fixtures: new Map() };
  contexts.set(context, state);
  const sockets = new Map();
  const binding = "__croffleE2eRpc";
  await context.exposeBinding(binding, async (_source, action, id, payload) => {
    if (action === "close") {
      sockets.delete(id);
      return null;
    }
    let calls = sockets.get(id);
    if (!calls) {
      calls = new Map();
      sockets.set(id, calls);
    }
    const frame = decodeFrame(
      typeof payload === "string" ? payload : Uint8Array.from(payload),
    );
    if (action === "send") {
      if (frame.payload.case === "invoke") {
        const invoke = frame.payload.value;
        const call = {
          method: invoke.method,
          input:
            invoke.data.length && invoke.method !== RpcMethod.IMAGE_UPLOAD
              ? decodeValue(invoke.data)
              : undefined,
          collect: replyCollector(),
        };
        calls.set(frame.id, call);
        state.events.emit("invoke", call);
        const fixture = state.fixtures.get(invoke.method);
        if (fixture) {
          if (fixture.once) state.fixtures.delete(invoke.method);
          const answer = await fixture.handle(call.input);
          const data = encodeValue(answer.body);
          if (data.length > CHUNK)
            throw new Error("RPC fixture exceeds one frame");
          return Array.from(
            encodeFrame({
              id: frame.id,
              payload: {
                case: "reply",
                value: {
                  status: answer.status ?? 200,
                  size: data.length,
                  data,
                },
              },
            }),
          );
        }
      } else if (frame.payload.case === "cancel") calls.delete(frame.id);
    } else {
      const call = calls.get(frame.id);
      if (call && frame.payload.case === "reply") {
        const answer = call.collect(frame.payload.value);
        if (answer) {
          calls.delete(frame.id);
          state.events.emit("reply", {
            ...answer,
            method: call.method,
            input: call.input,
          });
        }
      }
    }
    return null;
  });
  await context.addInitScript(
    ({ binding }) => {
      const NativeWebSocket = globalThis.WebSocket;
      const report = (error) => {
        // Binding failures are test failures, never page contents in diagnostics.
        queueMicrotask(() => {
          throw new Error("RPC observation failed", { cause: error });
        });
      };
      const snapshot = (data) => {
        if (typeof data === "string") return data;
        if (data instanceof Blob) {
          return data
            .arrayBuffer()
            .then((buffer) => Array.from(new Uint8Array(buffer)));
        }
        return Array.from(
          data instanceof ArrayBuffer
            ? new Uint8Array(data)
            : new Uint8Array(data.buffer, data.byteOffset, data.byteLength),
        );
      };
      globalThis.WebSocket = new Proxy(NativeWebSocket, {
        construct(target, args) {
          const socket = Reflect.construct(target, args);
          // In particular /rpc/media is the untouched native WebSocket object.
          if (new URL(socket.url).pathname !== "/rpc") return socket;
          const id = crypto.randomUUID();
          const send = socket.send.bind(socket);
          let outgoing = Promise.resolve();
          socket.send = (data) => {
            if (socket.readyState !== NativeWebSocket.OPEN) return send(data);
            const bytes = snapshot(data);
            outgoing = outgoing
              .then(async () => {
                const copied = await bytes;
                const reply = await globalThis[binding]("send", id, copied);
                if (socket.readyState !== NativeWebSocket.OPEN) return;
                if (reply === null) {
                  send(
                    typeof copied === "string"
                      ? copied
                      : Uint8Array.from(copied),
                  );
                } else {
                  const buffer = Uint8Array.from(reply).buffer;
                  socket.dispatchEvent(
                    new MessageEvent("message", {
                      data:
                        socket.binaryType === "arraybuffer"
                          ? buffer
                          : new Blob([buffer]),
                      origin: new URL(socket.url).origin,
                    }),
                  );
                }
              })
              .catch(report);
          };
          socket.addEventListener("message", (event) => {
            Promise.resolve(snapshot(event.data))
              .then((bytes) => globalThis[binding]("receive", id, bytes))
              .catch(report);
          });
          socket.addEventListener("close", () => {
            globalThis[binding]("close", id).catch(report);
          });
          return socket;
        },
      });
    },
    { binding },
  );
}
export function waitForRpc(page, method, timeout = 30000) {
  const events = contexts.get(page.context()).events;
  return new Promise((resolve, reject) => {
    const listen = (reply) => {
      if (reply.method !== method) return;
      clearTimeout(timer);
      events.off("reply", listen);
      resolve(reply);
    };
    const timer = setTimeout(() => {
      events.off("reply", listen);
      reject(new Error(`No RPC reply for method ${method}`));
    }, timeout);
    events.on("reply", listen);
  });
}
export function watchRpc(page, listener) {
  const events = contexts.get(page.context()).events;
  events.on("invoke", listener);
  return () => events.off("invoke", listener);
}
export function fixtureRpc(page, methods, handle, { once = false } = {}) {
  const fixtures = contexts.get(page.context()).fixtures;
  for (const method of methods) fixtures.set(method, { handle, once });
  return () => {
    for (const method of methods) fixtures.delete(method);
  };
}
