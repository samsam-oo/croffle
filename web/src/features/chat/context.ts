import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  flag,
  id,
  invalid,
  record,
  request,
  type Json,
} from "../connection/http";

export interface Preferences {
  readonly autoCompact: boolean;
  readonly keepWarm: boolean;
  /** Null when the engine predates this setting; it must not be sent back. */
  readonly recall: boolean | null;
}

export interface Reading extends Preferences {
  readonly accountId: number | null;
  readonly used: number | null;
  readonly window: number | null;
  readonly count: number;
  readonly kind: "native" | "fork" | "summary" | "excerpts" | "recovery" | null;
  readonly at: number | null;
  readonly before: number | null;
  readonly status: "idle" | "compacting" | "ready" | "failed" | "busy";
  readonly canCompact: boolean;
}

/** Counts, unlike IDs, can be zero. Null is never a measurement. */
function count(value: Json | undefined): number {
  return value === 0n ? 0 : id(value);
}

function tokens(value: Json | undefined): number | null {
  return value === null ? null : count(value);
}

/** Leave the account out only to inspect the last account that answered. */
export async function readContext(
  key: string,
  sessionId: bigint,
  accountId: number | undefined,
  action: "context" | "compact",
): Promise<Reading> {
  const fields = record(
    await request(
      action === "context" ? RpcMethod.CHAT_CONTEXT : RpcMethod.CHAT_COMPACT,
      key,
      {
        session_id: sessionId,
        ...(accountId === undefined ? {} : { account_id: accountId }),
      },
      undefined,
      12_000,
    ),
  );
  const account =
    fields["account_id"] === null ? null : id(fields["account_id"]);
  const kind = fields["compact_kind"];
  const status = fields["status"];
  if (
    (account !== null && accountId !== undefined && account !== accountId) ||
    (kind !== null &&
      kind !== "native" &&
      kind !== "fork" &&
      kind !== "summary" &&
      kind !== "excerpts" &&
      kind !== "recovery") ||
    (status !== "idle" &&
      status !== "busy" &&
      status !== "compacting" &&
      status !== "ready" &&
      status !== "failed")
  ) {
    throw invalid();
  }
  return {
    accountId: account,
    used: tokens(fields["used_tokens"]),
    window:
      fields["window_tokens"] === null ? null : id(fields["window_tokens"]),
    count: count(fields["compact_count"]),
    kind,
    at: fields["compact_at_ms"] === null ? null : id(fields["compact_at_ms"]),
    before: tokens(fields["before_tokens"]),
    status,
    canCompact: flag(fields["can_compact"]),
    autoCompact: flag(fields["auto_compact"]),
    keepWarm: flag(fields["keep_warm"]),
    recall: fields["recall"] === undefined ? null : flag(fields["recall"]),
  };
}

export async function saveContext(
  key: string,
  sessionId: bigint,
  preferences: Preferences,
): Promise<void> {
  const fields = record(
    await request(
      RpcMethod.CHAT_CONTEXT_SETTINGS,
      key,
      {
        session_id: sessionId,
        auto_compact: preferences.autoCompact,
        keep_warm: preferences.keepWarm,
        ...(preferences.recall === null ? {} : { recall: preferences.recall }),
      },
      undefined,
      12_000,
    ),
  );
  if (fields["ok"] !== true) throw invalid();
}
