/**
 * Which Codex accounts make each bot's pictures. The engine reports every
 * bot's effective choice, Automatic until it is changed. Loaded and saved by
 * policyAutosave.ts.
 */
import { id, invalid, list, record, text, type Json } from "../connection/http";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { PolicyRoute } from "./policyAutosave";

/** The most accounts the engine keeps in one list. */
export const MAX_IMAGE_ACCOUNTS = 32;

/**
 * `auto`: the bot's own Codex accounts in its model order, then the other
 * ones. `chosen`: these and no others, in order, by ID. The engine stores no
 * empty list; one is left when its accounts were removed, and stands for no
 * account at all, never for `auto`.
 */
export type ImagePolicy =
  | { readonly mode: "auto" }
  | { readonly mode: "chosen"; readonly accounts: readonly number[] }
  | { readonly mode: "off" };

function policy(value: Json): ImagePolicy {
  const fields = record(value);
  const mode = text(fields["mode"]);
  const count = Object.keys(fields).length;
  if (mode === "chosen" && count === 2) {
    const accounts = list(fields["accounts"] ?? null, MAX_IMAGE_ACCOUNTS).map(
      id,
    );
    if (new Set(accounts).size === accounts.length) {
      return { mode, accounts };
    }
  } else if ((mode === "auto" || mode === "off") && count === 1) {
    return { mode };
  }
  throw invalid();
}

export const IMAGES: PolicyRoute<ImagePolicy> = {
  get: RpcMethod.AI_IMAGES_GET,
  set: RpcMethod.AI_IMAGES_SET,
  field: "images",
  parse: policy,
};
