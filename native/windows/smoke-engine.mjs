// A private, one-device engine for the installed-app check. Serve the built
// web client unchanged. Exercise its actual pair, storage and /ws code; the
// full PostgreSQL engine also needs Unix sockets and is not a Windows binary.
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join } from "node:path";
import { WebSocketServer } from "ws";
import { EnvelopeSchema } from "../../web/src/generated/croffle/v1/envelope_pb.ts";

const web = createRequire(new URL("../../web/package.json", import.meta.url));
const { create, fromBinary, toBinary } = web("@bufbuild/protobuf");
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
  const ready = toBinary(
    EnvelopeSchema,
    create(EnvelopeSchema, {
      payload: { case: "ready", value: { deviceId: 1n } },
    }),
  );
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
      (headers.authorization !== undefined &&
        (!url.startsWith("/api/") ||
          !engine.pairs ||
          headers.authorization !== `Bearer ${key}`))
    )
      return refuse();

    if (method === "POST" && url === "/api/pair") {
      if (
        headers.origin !== engine.origin ||
        headers.authorization !== undefined
      )
        return refuse();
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
    if (headers.authorization) {
      switch (url) {
        case "/api/bots":
        case "/api/nodes":
        case "/api/devices":
          return json([]);
        case "/api/chat/tree":
          // The client sends this authenticated request after receiving Ready.
          engine.loaded = engine.sessions;
          return json({ chats: [], folders: [] });
        case "/api/telemetry":
          return json({ configured: false, enabled: false, asked: true });
        case "/api/notifications":
          return json({ gateway: null, enabled: false });
      }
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
    path: "/ws",
    maxPayload: 65536,
  });
  sockets.on("connection", (socket, request) => {
    socket.once("message", (bytes, binary) => {
      const frame = binary && fromBinary(EnvelopeSchema, bytes).payload;
      if (
        request.headers.host !== host ||
        request.headers.origin !== engine.origin ||
        socket.protocol !== "croffle.v1" ||
        !engine.pairs ||
        frame.case !== "authenticate" ||
        frame.value.key !== key
      ) {
        engine.failed = true;
        return socket.terminate();
      }
      engine.sessions++;
      socket.send(ready);
    });
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const host = `127.0.0.1:${server.address().port}`;
  engine.origin = `http://${host}`;
  engine.link = `${engine.origin}/#pair=${token}`;
  return engine;
}
