// A private, one-device engine for the installed-app check. Serve the built
// web client unchanged. Exercise its actual pair, storage and /rpc code; the
// full PostgreSQL engine also needs Unix sockets and is not a Windows binary.
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join } from "node:path";
import { WebSocketServer } from "ws";
import {
  RpcMethod,
  decodeFrame,
  encodeFrame,
  encodeValue,
} from "../../web/e2e/rpc.mjs";

const dist = join(import.meta.dirname, "../../web/dist");
const index = await readFile(join(dist, "index.html"));
const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".woff2": "font/woff2",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".wasm": "application/wasm",
};

export async function startEngine() {
  const token = randomBytes(32).toString("hex");
  const key = randomBytes(32).toString("hex");
  const expires = Date.now() + 300_000;
  const engine = {
    pairs: 0,
    sessions: 0,
    loaded: 0,
    probes: 0,
    failed: false,
    async close() {
      for (const client of sockets.clients) client.terminate();
      sockets.close();
      server.closeAllConnections();
      await new Promise((resolve) => server.close(resolve));
    },
  };

  const server = createServer(async (request, response) => {
    const { method, url, headers } = request;
    response.setHeader("Cache-Control", "no-store");
    function json(body, status = 200) {
      response.writeHead(status, { "Content-Type": "application/json" });
      response.end(JSON.stringify(body));
    }
    function refuse() {
      engine.failed = true;
      json({ error: "unauthorized" }, 401);
    }
    if (
      headers.host !== host ||
      /[a-f0-9]{64}|pair=/i.test(url) ||
      headers.referer?.includes(token) ||
      headers.authorization !== undefined
    )
      return refuse();

    if (method === "POST" && url === "/api/pair") {
      if (headers.origin !== engine.origin) return refuse();
      let body = "";
      for await (const chunk of request) {
        body += chunk;
        if (body.length > 512) return refuse();
      }
      let parsed;
      try {
        parsed = JSON.parse(body);
      } catch {
        return refuse();
      }
      if (
        engine.pairs !== 0 ||
        Date.now() >= expires ||
        parsed?.kind !== "device" ||
        parsed.token !== token ||
        Object.keys(parsed).length !== 2
      )
        return refuse();
      engine.pairs++;
      return json({ kind: "device", id: 1, key });
    }
    if (method !== "GET") return json({ error: "not_found" }, 404);
    if (url === "/healthz") {
      engine.probes++;
      return json({ status: "ok" });
    }
    if (url === "/") {
      response.writeHead(200, { "Content-Type": types[".html"] });
      return response.end(index);
    }
    const type = types[extname(url)];
    if (!type || !/^\/assets\/[a-z0-9_-][a-z0-9_.-]*$/i.test(url)) {
      return json({ error: "not_found" }, 404);
    }
    try {
      const content = await readFile(join(dist, url));
      response.writeHead(200, { "Content-Type": type });
      response.end(content);
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
      json({ error: "not_found" }, 404);
    }
  });
  const sockets = new WebSocketServer({
    server,
    path: "/rpc",
    maxPayload: 65536,
    handleProtocols: (protocols) =>
      protocols.has("croffle.rpc.v1") ? "croffle.rpc.v1" : false,
  });
  sockets.on("connection", (socket, request) => {
    let authenticated = false;
    let subscribed = false;
    let lastId = 0;
    const refuse = () => {
      engine.failed = true;
      socket.terminate();
    };
    socket.on("message", (bytes, binary) => {
      try {
        if (
          !binary ||
          request.headers.host !== host ||
          (request.headers.origin !== undefined &&
            request.headers.origin !== engine.origin) ||
          request.headers.authorization !== undefined ||
          socket.protocol !== "croffle.rpc.v1" ||
          !engine.pairs
        )
          return refuse();
        const frame = decodeFrame(bytes);
        const send = (payload) =>
          socket.send(encodeFrame({ id: frame.id, payload }));
        if (!authenticated) {
          if (
            frame.id !== 0 ||
            frame.timeoutMs !== 0 ||
            frame.payload.case !== "authenticate" ||
            frame.payload.value.key !== key ||
            frame.payload.value.cursor !== 0n
          )
            return refuse();
          authenticated = true;
          engine.sessions++;
          return send({ case: "ready", value: { deviceId: 1n } });
        }
        if (
          frame.payload.case === "ping" &&
          frame.id === 0 &&
          frame.timeoutMs === 0
        ) {
          return send(frame.payload);
        }
        if (frame.payload.case === "cancel" && frame.timeoutMs === 0) return;
        if (
          frame.id <= lastId ||
          frame.timeoutMs < 1 ||
          frame.timeoutMs > 180000
        )
          return refuse();
        lastId = frame.id;
        if (frame.payload.case === "subscribe") {
          if (subscribed || frame.payload.value.after !== 0n) return refuse();
          subscribed = true;
          return send({
            case: "subscribed",
            value: { through: 0n, ready: { deviceId: 1n } },
          });
        }
        if (frame.payload.case !== "invoke") return refuse();
        const invoke = frame.payload.value;
        if (
          invoke.size !== 0 ||
          invoke.data.length !== 0 ||
          invoke.target !== 0n ||
          invoke.index !== 0 ||
          invoke.port !== 0 ||
          invoke.cookie !== "" ||
          invoke.etag !== "" ||
          invoke.mime !== ""
        )
          return refuse();
        let status = 200;
        let body;
        switch (invoke.method) {
          case RpcMethod.BOTS_LIST:
          case RpcMethod.NODES_LIST:
          case RpcMethod.DEVICES_LIST:
            body = [];
            break;
          case RpcMethod.CHAT_TREE_GET:
            if (!subscribed) return refuse();
            engine.loaded = engine.sessions;
            body = { chats: [], folders: [] };
            break;
          case RpcMethod.TELEMETRY_GET:
            body = { configured: false, enabled: false, asked: true };
            break;
          case RpcMethod.NOTIFICATIONS_GET:
            body = { gateway: null, enabled: false };
            break;
          default:
            status = 404;
            body = { error: "not_found" };
        }
        const data = encodeValue(body);
        send({ case: "reply", value: { status, size: data.length, data } });
      } catch {
        refuse();
      }
    });
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const host = `127.0.0.1:${server.address().port}`;
  engine.origin = `http://${host}`;
  engine.link = `${engine.origin}/#pair=${token}`;
  return engine;
}
