import { flag, list, record, request, text, type Json } from "./http";

const PATH = "/api/federation";
const TIMEOUT_MS = 15_000;

export interface Federation {
  readonly enabled: boolean;
  readonly domain: string;
  readonly allowed: readonly string[];
  readonly blocked: readonly string[];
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
    await request("GET", PATH, key, undefined, undefined, TIMEOUT_MS),
  );
}

export async function setFederation(
  key: string,
  settings: Federation,
): Promise<Federation> {
  const { enabled, domain, allowed, blocked } = settings;
  return policy(
    await request(
      "POST",
      PATH,
      key,
      { enabled, domain, allowed, blocked },
      undefined,
      TIMEOUT_MS,
    ),
  );
}
