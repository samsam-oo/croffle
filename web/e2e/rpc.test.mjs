import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import test from "node:test";
import { WebSocketServer } from "ws";
import {
  RpcMethod,
  callRpc,
  decodeFrame,
  decodeValue,
  encodeFrame,
  encodeValue,
} from "./rpc.mjs";

const CHUNK = 49152;
const key = "b".repeat(64);

async function serve(t, handler) {
  const http = createServer();
  const sockets = new WebSocketServer({
    server: http,
    path: "/rpc",
    maxPayload: 65536,
  });
  const received = [];
  sockets.on("connection", (socket, request) => {
    socket.on("message", (bytes, binary) => {
      assert.equal(binary, true);
      const frame = decodeFrame(bytes);
      received.push(frame);
      if (frame.payload.case === "authenticate") {
        assert.equal(request.url, "/rpc");
        assert.equal(request.headers.authorization, undefined);
        assert.equal(socket.protocol, "croffle.rpc.v1");
        assert.equal(frame.id, 0);
        assert.equal(frame.payload.value.key, key);
        assert.equal(frame.payload.value.cursor, 0n);
        socket.send(
          encodeFrame({ payload: { case: "ready", value: { deviceId: 7n } } }),
        );
      } else handler(socket, frame);
    });
  });
  t.after(async () => {
    for (const client of sockets.clients) client.terminate();
    await new Promise((resolve) => sockets.close(resolve));
    await new Promise((resolve) => http.close(resolve));
  });
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  return { origin: `http://127.0.0.1:${http.address().port}`, received };
}

function reply(socket, id, body, status = 200) {
  const data = encodeValue(body);
  for (let offset = 0; offset < data.length; offset += CHUNK) {
    socket.send(
      encodeFrame({
        id,
        payload: {
          case: "reply",
          value: {
            status,
            size: data.length,
            offset,
            data: data.subarray(offset, offset + CHUNK),
          },
        },
      }),
    );
  }
}

test("typed login call preserves a structured domain refusal without retry or HTTP", async (t) => {
  const input = { account_id: 21, action: "poll" };
  const body = { error: "forbidden", detail: "another device" };
  const { origin, received } = await serve(t, (socket, frame) => {
    assert.equal(frame.id, 1);
    assert.equal(frame.timeoutMs, 180000);
    assert.equal(frame.payload.case, "invoke");
    assert.equal(frame.payload.value.method, RpcMethod.AI_LOGIN);
    assert.equal(frame.payload.value.size, frame.payload.value.data.length);
    assert.deepEqual(decodeValue(frame.payload.value.data), input);
    reply(socket, frame.id, body, 403);
  });
  assert.deepEqual(await callRpc(origin, key, RpcMethod.AI_LOGIN, input), {
    status: 403,
    body,
  });
  assert.equal(
    received.filter((frame) => frame.payload.case === "invoke").length,
    1,
  );
});

test("large domain input follows exact credits and a multiframe reply is reassembled", async (t) => {
  const input = { text: "a".repeat(CHUNK * 2) };
  const encoded = encodeValue(input);
  const output = { text: "b".repeat(CHUNK * 2 + 1) };
  const uploaded = new Uint8Array(encoded.length);
  let next = 0;
  const { origin } = await serve(t, (socket, frame) => {
    if (frame.payload.case === "invoke") {
      assert.equal(frame.payload.value.size, encoded.length);
      assert.equal(frame.payload.value.data.length, 0);
    } else {
      assert.equal(frame.payload.case, "chunk");
      const chunk = frame.payload.value;
      assert.equal(chunk.offset, next);
      assert.equal(chunk.data.length, Math.min(CHUNK, encoded.length - next));
      uploaded.set(chunk.data, next);
      next += chunk.data.length;
      if (next === encoded.length) {
        assert.deepEqual(decodeValue(uploaded), input);
        reply(socket, frame.id, output);
        return;
      }
    }
    socket.send(
      encodeFrame({
        id: frame.id,
        payload: { case: "credit", value: { offset: next } },
      }),
    );
  });
  assert.deepEqual(await callRpc(origin, key, RpcMethod.BOT_IMPORT, input), {
    status: 200,
    body: output,
  });
});

test("inconsistent reply offsets or metadata fail closed without replay", async (t) => {
  for (const change of [{ offset: CHUNK - 1 }, { status: 201 }]) {
    await t.test(JSON.stringify(change), async (t) => {
      const data = encodeValue({ text: "private".repeat(CHUNK) });
      const { origin, received } = await serve(t, (socket, frame) => {
        socket.send(
          encodeFrame({
            id: frame.id,
            payload: {
              case: "reply",
              value: {
                status: 200,
                size: data.length,
                data: data.subarray(0, CHUNK),
              },
            },
          }),
        );
        socket.send(
          encodeFrame({
            id: frame.id,
            payload: {
              case: "reply",
              value: {
                status: 200,
                size: data.length,
                offset: CHUNK,
                data: data.subarray(CHUNK, CHUNK * 2),
                ...change,
              },
            },
          }),
        );
      });
      await assert.rejects(callRpc(origin, key, RpcMethod.AI_GET), {
        message: "Invalid or refused RPC exchange",
      });
      assert.equal(
        received.filter((frame) => frame.payload.case === "invoke").length,
        1,
      );
    });
  }
});

test("repeated upload credit is rejected rather than resending a mutation chunk", async (t) => {
  const { origin, received } = await serve(t, (socket, frame) => {
    socket.send(
      encodeFrame({
        id: frame.id,
        payload: { case: "credit", value: { offset: 0 } },
      }),
    );
  });
  await assert.rejects(
    callRpc(origin, key, RpcMethod.BOT_IMPORT, { text: "x".repeat(CHUNK) }),
    { message: "Invalid or refused RPC exchange" },
  );
  assert.equal(
    received.filter((frame) => frame.payload.case === "chunk").length,
    1,
  );
});

test("fixture values retain wide integers and inert own-property names", () => {
  const input = JSON.parse('{"__proto__":{"safe":true},"name":"fixture"}');
  input.positive = (1n << 64n) - 1n;
  input.negative = -(1n << 63n);
  assert.deepEqual(decodeValue(encodeValue(input)), input);
  assert.throws(() => encodeValue(Number.MAX_SAFE_INTEGER + 1));
  assert.throws(() => encodeValue(Infinity));
});

test("frame observation rejects unknown fields, duplicate encodings and missing payloads", () => {
  const frame = encodeFrame({ id: 1, payload: { case: "ok", value: {} } });
  assert.throws(() =>
    decodeFrame(Buffer.concat([frame, Buffer.from([0xa0, 0x06, 1])])),
  );
  assert.throws(() => decodeFrame(Buffer.concat([frame, Buffer.from([8, 1])])));
  assert.throws(() => decodeFrame(new Uint8Array()));
});
