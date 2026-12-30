/**
 * The owner's answer to an app that asks to connect to a bot
 * (ConnectedAppConsent). The app's name and address come from the app
 * itself: the name is only ever shown as text, and the browser goes only to
 * the exact address the owner was shown.
 */
import type { PlainKey } from "../../i18n";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  RequestError,
  id,
  invalid,
  list,
  record,
  text,
} from "../connection/http";
import { connectPost, readAppName, scopes, texts } from "../settings/connect";

/** Code of a reply that names another address than the one shown. */
const ELSEWHERE = "elsewhere";
const LOOPBACK = /^(?:localhost|127(?:\.\d{1,3}){3}|\[::1\])$/;

/** An app waiting for the owner's answer. */
export interface ConnectingApp {
  /** What the app calls itself, unverified, or empty; see `appLabel`. */
  readonly name: string;
  /** Where the answer goes. */
  readonly callback: URL;
  /** Whether that is an app on the device the page is open on. */
  readonly local: boolean;
  readonly bots: readonly { readonly id: number; readonly name: string }[];
  /** What it asks for; all known permissions. */
  readonly scopes: readonly string[];
}

export type Decision =
  | {
      readonly op: "allow";
      readonly bot_id: number;
      readonly scopes: readonly string[];
      /**
       * Exactly when `scopes` has the full chat, which the owner turned on
       * here: without it the engine refuses that permission, such as from an
       * older page that called it something smaller.
       */
      readonly enable_chat?: boolean;
    }
  | { readonly op: "deny" };

/** `value` as a callback address: HTTPS, or HTTP to this device; else null. */
function callbackUrl(value: string): URL | null {
  const url = URL.parse(value);
  return url !== null &&
    (url.protocol === "https:" ||
      (url.protocol === "http:" && LOOPBACK.test(url.hostname))) &&
    url.username === "" &&
    url.password === "" &&
    url.hash === ""
    ? url
    : null;
}

/** Reads who asks for what; it changes nothing and may be repeated. */
export function inspect(key: string, request: string): Promise<ConnectingApp> {
  return connectPost(
    key,
    RpcMethod.CONNECTED_APP_CONSENT,
    { op: "inspect", request },
    (value) => {
      const fields = record(value);
      const callback = callbackUrl(text(fields["redirect_uri"]));
      const requested = texts(fields["scopes"]);
      if (
        callback === null ||
        !requested.every((scope) => scopes.includes(scope))
      ) {
        throw invalid();
      }
      return {
        name: readAppName(fields["client_name"]),
        callback,
        local: LOOPBACK.test(callback.hostname),
        bots: list(fields["bots"] ?? null).map((entry) => {
          const bot = record(entry);
          return { id: id(bot["id"]), name: text(bot["name"]) };
        }),
        scopes: requested,
      };
    },
  );
}

/**
 * Answers the request, once, and resolves to the address that carries the
 * answer to the app: `callback` with only its query changed, or it is refused.
 */
export function answer(
  key: string,
  request: string,
  decision: Decision,
  callback: URL,
): Promise<string> {
  return connectPost(
    key,
    RpcMethod.CONNECTED_APP_CONSENT,
    { ...decision, request },
    (value) => {
      const target = callbackUrl(text(record(value)["redirect_uri"]));
      if (
        target?.origin !== callback.origin ||
        target.pathname !== callback.pathname
      ) {
        throw new RequestError(0, ELSEWHERE);
      }
      return target.href;
    },
  );
}

export interface Failure {
  readonly reason: PlainKey;
  /** The request is over: only the app can start a new one. */
  readonly ended: boolean;
}

/** Why `inspect`, or with `answering` why `answer`, failed. */
export function explain(error: unknown, answering = false): Failure {
  if (!(error instanceof RequestError)) {
    return { reason: "connect.consent.problem.unreachable", ended: false };
  }
  if (error.code === ELSEWHERE) {
    return { reason: "connect.consent.problem.elsewhere", ended: true };
  }
  if (error.status === 401) {
    return { reason: "connect.consent.problem.unpaired", ended: false };
  }
  if (error.status === 429) {
    // The engine also answers so when the chosen bot's connections are full.
    return {
      reason: answering
        ? "connect.consent.problem.full"
        : "connect.consent.problem.limited",
      ended: false,
    };
  }
  return error.status >= 400 && error.status < 500
    ? { reason: "connect.consent.problem.ended", ended: true }
    : { reason: "connect.consent.problem.unavailable", ended: false };
}
