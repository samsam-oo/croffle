import { existsSync, readFileSync } from "node:fs";
import { BlockList, isIP, type Server } from "node:net";
import { basename } from "node:path";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import type { CSSOptions, Plugin } from "vite";
import { defineConfig } from "vitest/config";

type PostcssOptions = Exclude<CSSOptions["postcss"], string | undefined>;
/** Named through Vite, since PostCSS is a dependency of Vite's only. */
type PostcssPlugin = Extract<
  NonNullable<PostcssOptions["plugins"]>[number],
  { postcssPlugin: string }
>;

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
    transformIndexHtml(_html, { bundle, chunk }) {
      // In development Vite serves the source module directly.
      const scripts = new Set(["src/main.tsx"]);
      if (chunk) {
        scripts.clear();
        for (const name of chunk.dynamicImports) {
          scripts.add(name);
          // With what it shares with chunks loaded later. Vite itself does so
          // for what boot needs.
          const app = bundle?.[name];
          if (app?.type !== "chunk") continue;
          for (const shared of app.imports) {
            if (!chunk.imports.includes(shared)) scripts.add(shared);
          }
        }
      }
      return [...scripts].map((script) => ({
        tag: "link",
        attrs: { rel: "modulepreload", href: `/${script}`, crossorigin: "" },
      }));
    },
  };
}

/** The script that picks the theme before the first paint. */
const FIRST_THEME = "src/features/theme/first.ts";

/**
 * Loads it as a classic script in <head>, which the first paint waits for.
 * The build gives it a file of its own, with a hashed name like the others,
 * as the engine has `/assets/` cached for good.
 */
function firstTheme(): Plugin {
  let building = false;
  return {
    name: "croffle:first-theme",
    configResolved({ command }) {
      building = command === "build";
    },
    buildStart() {
      if (building) this.emitFile({ type: "chunk", id: FIRST_THEME });
    },
    transformIndexHtml(_html, { bundle }) {
      const built = Object.values(bundle ?? {}).find(
        (file) =>
          file.type === "chunk" && file.facadeModuleId?.endsWith(FIRST_THEME),
      );
      return [
        {
          tag: "script",
          attrs: { src: `/${built?.fileName ?? FIRST_THEME}` },
          injectTo: "head",
        },
      ];
    },
  };
}

/** What the picker shows of an emoji in one language. */
interface Emoji {
  readonly emoji: string;
  readonly hexcode: string;
  readonly label: string;
  readonly tags?: readonly string[];
  readonly group?: number;
  readonly order?: number;
  readonly version: number;
  readonly skins?: readonly {
    readonly emoji: string;
    readonly tone: number | readonly number[];
  }[];
}

/** The module that `src/emoji.d.ts` declares. */
const EMOJI = "virtual:emoji";
/** Skin tones and hair, which are no emoji of their own. */
const COMPONENTS = 2;

/**
 * Serves the emoji with their English and Korean names and search words, in
 * Unicode's order, out of emojibase-data: its files have far more than the
 * picker needs.
 */
function emoji(): Plugin {
  const read = (language: string) =>
    JSON.parse(
      readFileSync(
        new URL(
          `node_modules/emojibase-data/${language}/data.json`,
          import.meta.url,
        ),
        "utf8",
      ),
    ) as readonly Emoji[];
  return {
    name: "croffle:emoji",
    resolveId: (id) => (id === EMOJI ? `\0${EMOJI}` : null),
    load(id) {
      if (id !== `\0${EMOJI}`) return null;
      const korean = new Map(read("ko").map((each) => [each.hexcode, each]));
      const rows = read("en")
        .filter(({ group }) => group !== undefined && group !== COMPONENTS)
        .sort((a, b) => (a.order ?? 0) - (b.order ?? 0))
        .map(({ emoji, group, hexcode, label, tags = [], version, skins }) => {
          const ko = korean.get(hexcode);
          return [
            emoji,
            group,
            version,
            label,
            tags.join("|"),
            ko?.label ?? label,
            ko?.tags?.join("|") ?? "",
            // Of two people, those with the same tone.
            (skins ?? [])
              .filter(({ tone }) => typeof tone === "number")
              .map((skin) => skin.emoji)
              .join("|"),
          ];
        });
      // A string parses faster than the literal it holds.
      return `export default JSON.parse(${JSON.stringify(JSON.stringify(rows))});`;
    },
  };
}

/** The licenses of what is bundled, by name, in this folder. */
const LICENSES = {
  geist: "node_modules/@fontsource-variable/geist/LICENSE",
  "geist-mono": "node_modules/@fontsource-variable/geist-mono/LICENSE",
  pdfjs: "node_modules/pdfjs-dist/LICENSE",
  "pdfjs-cmaps": "node_modules/pdfjs-dist/cmaps/LICENSE",
  pretendard: "node_modules/pretendard/dist/LICENSE.txt",
  emojibase: "node_modules/emojibase-data/LICENSE",
  // The names of the emoji come from its CLDR.
  unicode: "licenses/unicode.txt",
};

/**
 * Puts them in the build, as OFL-1.1, Apache-2.0, MIT, the Unicode License,
 * and Adobe's license of the CMaps ask. The engine serves only `assets/`, so these stay files of the
 * installation.
 */
function licenses(): Plugin {
  return {
    name: "croffle:licenses",
    apply: "build",
    generateBundle() {
      for (const [name, path] of Object.entries(LICENSES)) {
        this.emitFile({
          type: "asset",
          fileName: `licenses/${name}.txt`,
          source: readFileSync(new URL(path, import.meta.url)),
        });
      }
    },
  };
}

/** The Hangul blocks of Unicode, first and last code point. */
const HANGUL = [
  [0x1100, 0x11ff],
  [0x3130, 0x318f],
  [0x3200, 0x321e],
  [0x3260, 0x327f],
  [0xa960, 0xa97f],
  [0xac00, 0xd7ff],
] as const;

/** The Hangul part of a `unicode-range`, or "" if it has none. */
function hangulRange(value: string): string {
  const ranges: string[] = [];
  for (const [, from = "", to = from] of value.matchAll(
    /U\+([\da-f]+)(?:-([\da-f]+))?/gi,
  )) {
    const [start, end] = [parseInt(from, 16), parseInt(to, 16)];
    for (const [first, last] of HANGUL) {
      const [low, high] = [Math.max(start, first), Math.min(end, last)];
      if (low > high) continue;
      const hex = low.toString(16);
      ranges.push(low === high ? `U+${hex}` : `U+${hex}-${high.toString(16)}`);
    }
  }
  return ranges.join(", ");
}

/**
 * Keeps Pretendard to Hangul. Its files also list Latin, symbols, kana and
 * hanja, some without a glyph for them, so any other text with an arrow or a
 * kanji would fetch one, and Japanese would mix two typefaces.
 */
const hangulOnly = {
  postcssPlugin: "croffle:hangul-only",
  // Before Vite rewrites the URLs, so that a file no longer named is not built.
  Once(root) {
    root.walkAtRules("font-face", (face) => {
      let family = "";
      face.walkDecls("font-family", (decl) => {
        family = decl.value;
      });
      if (!family.includes("Pretendard")) return;
      face.walkDecls("unicode-range", (decl) => {
        decl.value = hangulRange(decl.value);
        if (decl.value === "") face.remove();
      });
    });
  },
} satisfies PostcssPlugin;

export default defineConfig({
  css: { postcss: { plugins: [hangulOnly] } },
  plugins: [
    react(),
    tailwindcss(),
    localNetworkOnly(),
    linkedDependencyMaps(),
    preloadApp(),
    firstTheme(),
    emoji(),
    licenses(),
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
