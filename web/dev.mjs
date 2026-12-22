/**
 * The web dev server of `pnpm dev` (../scripts/dev.mjs): Vite with the
 * plugins of vite.config.ts and hot reload, open to the local network on
 * 0.0.0.0:5173, and the engine routes proxied to the engine on
 * 127.0.0.1:3000. `pnpm --dir web run dev` stays on loopback without a
 * proxy.
 *
 * Every proxied request reaches the engine from the same address (the
 * engine runs in Docker, behind its port published on 127.0.0.1:3000, and
 * sees a private Docker network address), so the engine's address policy
 * (ADR 0015) cannot tell clients apart and is applied here instead: a TCP
 * connection from anything but a loopback, private (RFC 1918), or
 * link-local IPv4 address is closed before it is read, for HTTP and
 * WebSocket alike. The proxy keeps `Host` and `Origin` for the engine's
 * same-origin check and adds no forwarding headers. Vite's host check
 * stays on and also covers the proxied WebSocket upgrades; CORS is off;
 * files are served only from this directory and the dependency store,
 * with Vite's default deny list (.env files, keys, .git).
 */

import { BlockList, isIP } from "node:net";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { createServer } from "vite";

const root = fileURLToPath(new URL(".", import.meta.url));
const engine = "http://127.0.0.1:3000";

const local = new BlockList();
local.addSubnet("127.0.0.0", 8);
local.addSubnet("10.0.0.0", 8);
local.addSubnet("172.16.0.0", 12);
local.addSubnet("192.168.0.0", 16);
local.addSubnet("169.254.0.0", 16);

/** Whether `address` is a loopback, private, or link-local IPv4 address. */
function isLocal(address) {
  const family = isIP(address ?? "");
  // IPv4-mapped IPv6 addresses match the IPv4 subnets.
  return family !== 0 && local.check(address, family === 4 ? "ipv4" : "ipv6");
}

/**
 * Vite's default host check (IP literals, localhost, *.localhost), which
 * Vite applies to HTTP and its own WebSocket but not to proxied upgrades.
 */
function isAllowedHost(host) {
  if (host === undefined) return true;
  if (host === "" || /[/\\@?#]/.test(host)) return false;
  let hostname;
  try {
    ({ hostname } = new URL(`http://${host}`));
  } catch {
    return false;
  }
  return (
    isIP(hostname.replace(/^\[(.*)\]$/, "$1")) !== 0 ||
    hostname === "localhost" ||
    hostname.endsWith(".localhost")
  );
}

/** Starts the dev server and returns it listening; stop it with `close()`. */
export async function startWeb() {
  const server = await createServer({
    configFile: join(root, "vite.config.ts"),
    root,
    // Apart from the cache of any other Vite dev server of this checkout.
    cacheDir: join(root, "node_modules", ".vite-5173"),
    clearScreen: false,
    server: {
      host: "0.0.0.0",
      port: 5173,
      strictPort: true,
      cors: false,
      fs: {
        // pnpm's store, in web/ or in the workspace root depending on the
        // install, holds only packages.
        allow: [root, join(root, "..", "node_modules", ".pnpm")],
      },
      proxy: {
        // /api and below, /ws, /node, and /healthz, with or without a query;
        // never /node_modules or Vite's own paths.
        "^/(?:api|ws|node|healthz)(?:[/?]|$)": {
          target: engine,
          ws: true,
          changeOrigin: false,
          xfwd: false,
          bypass: (request) =>
            isAllowedHost(request.headers.host) ? undefined : false,
        },
      },
    },
  });
  server.httpServer.prependListener("connection", (socket) => {
    if (!isLocal(socket.remoteAddress)) socket.destroy();
  });
  try {
    await server.listen();
  } catch (error) {
    await server.close();
    throw error;
  }
  // Leave out the addresses of public interfaces, which are refused.
  const urls = server.resolvedUrls;
  const shown = urls.network.map((url) => isLocal(new URL(url).hostname));
  server.resolvedUrls = {
    ...urls,
    network: urls.network.filter((_, index) => shown[index]),
    networkInterfaceNames: urls.networkInterfaceNames?.filter(
      (_, index) => shown[index],
    ),
  };
  server.printUrls();
  return server;
}
