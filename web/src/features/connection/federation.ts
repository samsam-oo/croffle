import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  count,
  flag,
  list,
  record,
  request,
  RequestError,
  text,
  type Json,
} from "./http";

const TIMEOUT_MS = 15_000;

export interface Federation {
  readonly enabled: boolean;
  readonly domain: string;
  readonly allowed: readonly string[];
  readonly blocked: readonly string[];
}

/** What another public domain ends, across all accounts of the engine. */
export interface Relations {
  readonly friends: number;
  readonly requests: number;
  readonly chats: number;
}

/** The refusal of a domain change that was not confirmed, else null. */
export function unconfirmed(cause: unknown): Relations | null {
  if (!(cause instanceof RequestError) || cause.code !== "domain_in_use") {
    return null;
  }
  const { friends, requests, chats } = cause.details;
  return {
    friends: count(friends),
    requests: count(requests),
    chats: count(chats),
  };
}

function policy(value: Json): Federation {
  const fields = record(value);
  return {
    enabled: flag(fields["enabled"]),
    domain: text(fields["domain"]),
    allowed: list(fields["allowed"] ?? null).map(text),
    blocked: list(fields["blocked"] ?? null).map(text),
  };
}

/** On a member's device only the enabled public address is disclosed. */
export async function getFederation(key: string): Promise<Federation> {
  return policy(
    await request(
      RpcMethod.FEDERATION_GET,
      key,
      undefined,
      undefined,
      TIMEOUT_MS,
    ),
  );
}

/**
 * Another domain needs `from`, the one last loaded, and `confirm` if it ends
 * relations with other servers (see `unconfirmed`).
 */
export async function setFederation(
  key: string,
  settings: Federation,
  change: { readonly from?: string; readonly confirm?: true } = {},
): Promise<Federation> {
  const { enabled, domain, allowed, blocked } = settings;
  return policy(
    await request(
      RpcMethod.FEDERATION_CHANGE,
      key,
      { enabled, domain, allowed, blocked, ...change },
      undefined,
      TIMEOUT_MS,
    ),
  );
}
