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
 * (ADR 0015) cannot tell clients apart and is applied here instead, by the
 * local network plugin of vite.config.ts: a TCP connection from anything
 * but a loopback, private (RFC 1918), or link-local IPv4 address is closed
 * before it is read, for HTTP and WebSocket alike. The proxy keeps `Host`
 * and `Origin` for the engine's same-origin check and adds no forwarding
 * headers. Vite's host check stays on and also covers the proxied
 * WebSocket upgrades; CORS is off;
 * files are served only from this directory and the dependency store,
 * with Vite's default deny list (.env files, keys, .git).
 */

import { isIP } from "node:net";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { createServer } from "vite";

const root = fileURLToPath(new URL(".", import.meta.url));
const engine = "http://127.0.0.1:3000";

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
        // Bootstrap, peer exchanges and the external OAuth callback stay HTTP.
        // Typed RPC includes media; retired paired /api and /ws never reach the engine.
        "^/(?:api/(?:pair|app-versions|people/exchange|federation/(?:exchange|link)|mcp/oauth/callback)(?:[?]|$)|rpc(?:[/?]|$)|node(?:[?]|$)|healthz(?:[?]|$))":
          {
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
  try {
    await server.listen();
  } catch (error) {
    await server.close();
    throw error;
  }
  server.printUrls();
  return server;
}
