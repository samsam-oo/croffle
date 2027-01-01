/** The proxy a bot's browser connects through; an empty `server` is none. */
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { PlainKey } from "../../i18n";
import {
  flag,
  invalid,
  record,
  request,
  RequestError,
  text,
  type Body,
} from "../connection/http";
import { exceedsBytes } from "../profile/api";

export interface BrowserProxy {
  /** `<scheme>://<host>:<port>` as the engine keeps it, or "". */
  readonly server: string;
  readonly username: string;
  /** The password itself never leaves the engine. */
  readonly hasPassword: boolean;
}

export interface ProxyInput {
  readonly server: string;
  readonly username: string;
  readonly password: string;
}

export interface ProxyProblem {
  readonly field: keyof ProxyInput;
  readonly key: PlainKey;
}

const MAX_SERVER_BYTES = 300;
const MAX_USERNAME_BYTES = 255;
const MAX_PASSWORD_BYTES = 1024;
const MAX_REPLY_BYTES = 16 * 1024;
const LIMIT_MS = 15_000;
const CANONICAL =
  /^(?:https?|socks5):\/\/(?:[a-z0-9._-]+|\[[0-9a-f:.]+\]):[1-9]\d{0,4}$/;

/**
 * Whether the host, as `URL` writes it, is this computer, link-local, or
 * unspecified; the engine refuses the same ones.
 */
function isLocalHost(host: string): boolean {
  const name = host.replace(/\.+$/, "");
  if (name === "localhost" || name.endsWith(".localhost")) return true;
  const mapped = /^\[::ffff:([0-9a-f]+):([0-9a-f]+)\]$/.exec(host);
  if (mapped !== null) {
    const high = parseInt(mapped[1] ?? "", 16);
    return (
      high >> 8 === 127 ||
      high === 0xa9fe ||
      (high === 0 && parseInt(mapped[2] ?? "", 16) === 0)
    );
  }
  return (
    /^(?:127\.\d+\.\d+\.\d+|169\.254\.\d+\.\d+|0\.0\.0\.0)$/.test(host) ||
    /^\[(?:::1?|fe[89ab][0-9a-f]:.*)\]$/.test(host)
  );
}

/**
 * The canonical form of a typed address, `http` without a scheme, or why it
 * cannot be a proxy.
 */
export function proxyServer(
  typed: string,
): { readonly server: string } | { readonly key: PlainKey } {
  const input = typed.trim();
  if (input === "") return { server: "" };
  const malformed = { key: "settings.browserProxy.invalid.address" } as const;
  const [, scheme = "http", rest = ""] =
    /^(?:([^:/?#@]*):\/\/)?(.*)$/s.exec(input) ?? [];
  const protocol = scheme.toLowerCase();
  if (!/^(?:https?|socks5)$/.test(protocol)) return malformed;
  const authority = rest.replace(/\/$/, "");
  if (/[@/\\?#]/.test(authority)) {
    return { key: "settings.browserProxy.invalid.extra" };
  }
  const [, host = "", digits = ""] =
    /^(\[[^\]]*\]|[^:\s,;]+):(\d+)$/.exec(authority) ?? [];
  const port = Number(digits);
  // `URL` checks and normalizes the host only for the schemes of the web.
  const url = `http://${host}/`;
  if (port < 1 || port > 65_535 || !URL.canParse(url)) return malformed;
  const { hostname } = new URL(url);
  const server = `${protocol}://${hostname}:${String(port)}`;
  if (!CANONICAL.test(server) || server.length > MAX_SERVER_BYTES) {
    return malformed;
  }
  return isLocalHost(hostname)
    ? { key: "settings.browserProxy.invalid.local" }
    : { server };
}

/** Why the credentials cannot go to the canonical `server`, or null. */
export function credentialsProblem({
  server,
  username,
  password,
}: ProxyInput): ProxyProblem | null {
  if (server.startsWith("socks5:") && (username !== "" || password !== "")) {
    return {
      field: username === "" ? "password" : "username",
      key: "settings.browserProxy.invalid.socks5",
    };
  }
  if (username.includes(":")) {
    return {
      field: "username",
      key: "settings.browserProxy.invalid.colon",
    };
  }
  if (/\p{Cc}/u.test(username) || exceedsBytes(username, MAX_USERNAME_BYTES)) {
    return {
      field: "username",
      key: "settings.browserProxy.invalid.username",
    };
  }
  if (username === "" && password !== "") {
    return {
      field: "username",
      key: "settings.browserProxy.invalid.noUsername",
    };
  }
  if (/\p{Cc}/u.test(password) || exceedsBytes(password, MAX_PASSWORD_BYTES)) {
    return {
      field: "password",
      key: "settings.browserProxy.invalid.password",
    };
  }
  return null;
}

async function post(
  key: string,
  body: Readonly<Record<string, Body>>,
): Promise<BrowserProxy> {
  const fields = record(
    await request(RpcMethod.BOT_PROFILE, key, body, MAX_REPLY_BYTES, LIMIT_MS),
  );
  const server = text(fields["server"]);
  const username = text(fields["username"]);
  const hasPassword = flag(fields["has_password"]);
  if (
    (server === "" ? username !== "" : !CANONICAL.test(server)) ||
    (username === "" && hasPassword)
  ) {
    throw invalid();
  }
  return { server, username, hasPassword };
}

export function loadProxy(key: string, botId: number): Promise<BrowserProxy> {
  return post(key, { op: "proxy", bot_id: botId });
}

/** Without `password` the saved one stays; "" removes it. */
export function saveProxy(
  key: string,
  botId: number,
  input: {
    readonly server: string;
    readonly username: string;
    readonly password?: string;
  },
): Promise<BrowserProxy> {
  const { server, username, password } = input;
  return post(key, {
    op: "save_proxy",
    bot_id: botId,
    server,
    username,
    ...(password === undefined ? {} : { password }),
  });
}

/** Never show what the engine says itself. */
export function saveFailure(error: unknown): PlainKey {
  switch (error instanceof RequestError ? error.status : 0) {
    case 400:
      return "settings.browserProxy.failed.refused";
    case 401:
    case 403:
      return "settings.browserProxy.failed.access";
    case 429:
      return "settings.browserProxy.failed.limited";
    default:
      return "settings.browserProxy.failed.unconfirmed";
  }
}
