import { existsSync } from "node:fs";
import { BlockList, isIP, type Server } from "node:net";
import { basename } from "node:path";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

/** The host of every dev server that does not ask for another one. */
const LOOPBACK = "127.0.0.1";

const local = new BlockList();
local.addAddress("::1", "ipv6");
local.addSubnet("127.0.0.0", 8);
local.addSubnet("10.0.0.0", 8);
local.addSubnet("172.16.0.0", 12);
local.addSubnet("192.168.0.0", 16);
local.addSubnet("169.254.0.0", 16);

/** Whether `address` is loopback, or a private or link-local IPv4 address. */
function isLocal(address = ""): boolean {
  const family = isIP(address);
  // IPv4-mapped IPv6 addresses match the IPv4 subnets.
  return family !== 0 && local.check(address, family === 4 ? "ipv4" : "ipv6");
}

/**
 * Refuses connections to any dev server, whatever its host, from outside
 * this machine and the local network. A plugin, because Vite replaces its
 * HTTP server when it restarts on a config change and runs only the hooks
 * again.
 */
function localNetworkOnly(): Plugin {
  return {
    name: "croffle:local-network-only",
    apply: "serve",
    configureServer(server) {
      const httpServer: Server | null = server.httpServer;
      if (httpServer === null) return;

      httpServer.prependListener("connection", (socket) => {
        if (!isLocal(socket.remoteAddress)) socket.destroy();
      });

      // Leave out the addresses of public interfaces, which are refused.
      httpServer.once("listening", () => {
        const urls = server.resolvedUrls;
        if (urls === null) return;
        const shown = urls.network.map((url) => isLocal(new URL(url).hostname));
        const names = urls.networkInterfaceNames;
        server.resolvedUrls = {
          ...urls,
          network: urls.network.filter((_, index) => shown[index]),
          ...(names && {
            networkInterfaceNames: names.filter((_, index) => shown[index]),
          }),
        };
      });
    },
  };
}

/**
 * Links the source maps of pre-bundled dependencies instead of inlining
 * them, on dev servers open to the network: they are most of the bytes of a
 * first load, and browsers fetch a linked map only for their developer
 * tools. Vite serves the map files next to the scripts.
 */
function linkedDependencyMaps(): Plugin {
  return {
    name: "croffle:linked-dependency-maps",
    apply: "serve",
    applyToEnvironment: ({ config }) => config.server.host !== LOOPBACK,
    transform(code, id) {
      const { environment } = this;
      if (
        environment.mode !== "dev" ||
        !environment.depsOptimizer?.isOptimizedDepFile(id)
      ) {
        return null;
      }
      const map = `${id.replace(/\?.*$/, "")}.map`;
      if (!existsSync(map)) return null;
      return {
        code: `${code}\n//# sourceMappingURL=${basename(map)}\n`,
        // Empty mappings keep Vite from inlining the map it loaded.
        map: { mappings: "" },
      };
    },
  };
}

/** Download the app alongside boot without making boot depend on it. */
function preloadApp(): Plugin {
  return {
    name: "croffle:preload-app",
    transformIndexHtml(_html, { chunk }) {
      // In development Vite serves the source module directly.
      const scripts = chunk ? chunk.dynamicImports : ["src/main.tsx"];
      return scripts.map((script) => ({
        tag: "link",
        attrs: { rel: "modulepreload", href: `/${script}`, crossorigin: "" },
      }));
    },
  };
}

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    localNetworkOnly(),
    linkedDependencyMaps(),
    preloadApp(),
  ],
  server: {
    host: LOOPBACK,
    strictPort: true,
  },
  preview: {
    host: "127.0.0.1",
    strictPort: true,
  },
  build: {
    sourcemap: false,
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["./src/test/setup.ts"],
    restoreMocks: true,
    unstubEnvs: true,
    unstubGlobals: true,
  },
});
