/**
 * `UsageGet`: what the AI runs of this account used, summed by the engine
 * (ADR 0357). Null is what no run reported, never 0.
 */
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { invalid, requestPlainIfChanged } from "../connection/http";
import { isDay, type Range } from "./period";

const LIMIT_MS = 15_000;
/** A row takes about 200 bytes, and there is one per day. */
const MAX_BYTES = 8 * 1024 * 1024;

export interface Sums {
  readonly runs: number;
  /** Of them, those that did not report everything. */
  readonly incomplete: number;
  /** Input neither read from nor written to the cache. */
  readonly input: number | null;
  readonly cache_write: number | null;
  readonly cache_read: number | null;
  /** With the reasoning. */
  readonly output: number | null;
  readonly reasoning: number | null;
  /** US dollars at list price, of what has one. */
  readonly cost: number | null;
  /** Some of its tokens have no price and are missing from the cost. */
  readonly unpriced: boolean;
}

export type DaySums = Sums & { readonly day: string };
/** Both null for the engine's own runs. */
export type BotSums = Sums &
  (
    | { readonly id: number; readonly name: string; readonly deleted: boolean }
    | { readonly id: null; readonly name: null; readonly deleted: boolean }
  );
/** The model is empty where nothing named it. */
export type ModelSums = Sums & {
  readonly provider: string;
  readonly model: string;
};
export type KindSums = Sums & { readonly kind: string };

export interface Usage {
  /** The date of the price table. */
  readonly prices_as_of: string;
  readonly total: Sums;
  /** Models without a price, empty for an unknown one. */
  readonly unpriced: readonly string[];
  readonly days: readonly DaySums[];
  readonly bots: readonly BotSums[];
  readonly models: readonly ModelSums[];
  readonly kinds: readonly KindSums[];
}

type Fields = Readonly<Record<string, unknown>>;

function fields(value: unknown): Fields {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw invalid();
  }
  return value as Fields;
}

function items<T>(value: unknown, read: (item: unknown) => T): readonly T[] {
  if (!Array.isArray(value)) throw invalid();
  return value.map(read);
}

function text(value: unknown): string {
  if (typeof value !== "string") throw invalid();
  return value;
}

function flag(value: unknown): boolean {
  if (typeof value !== "boolean") throw invalid();
  return value;
}

function count(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    throw invalid();
  }
  return value;
}

function tokens(value: unknown): number | null {
  return value === null ? null : count(value);
}

function dollars(value: unknown): number | null {
  if (value === null) return null;
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw invalid();
  }
  return value;
}

function day(value: unknown): string {
  const found = text(value);
  if (!isDay(found)) throw invalid();
  return found;
}

function sums(entry: Fields): Sums {
  return {
    runs: count(entry["runs"]),
    incomplete: count(entry["incomplete"]),
    input: tokens(entry["input"]),
    cache_write: tokens(entry["cache_write"]),
    cache_read: tokens(entry["cache_read"]),
    output: tokens(entry["output"]),
    reasoning: tokens(entry["reasoning"]),
    cost: dollars(entry["cost"]),
    unpriced: flag(entry["unpriced"]),
  };
}

function bot(value: unknown): BotSums {
  const entry = fields(value);
  const deleted = flag(entry["deleted"]);
  if (entry["id"] === null && entry["name"] === null) {
    return { ...sums(entry), id: null, name: null, deleted };
  }
  return {
    ...sums(entry),
    id: count(entry["id"]),
    name: text(entry["name"]),
    deleted,
  };
}

function usage(value: unknown): Usage {
  const reply = fields(value);
  return {
    prices_as_of: day(reply["prices_as_of"]),
    total: sums(fields(reply["total"])),
    unpriced: items(reply["unpriced"], text),
    days: items(reply["days"], (item) => {
      const entry = fields(item);
      return { ...sums(entry), day: day(entry["day"]) };
    }),
    bots: items(reply["bots"], bot),
    models: items(reply["models"], (item) => {
      const entry = fields(item);
      return {
        ...sums(entry),
        provider: text(entry["provider"]),
        model: text(entry["model"]),
      };
    }),
    kinds: items(reply["kinds"], (item) => {
      const entry = fields(item);
      return { ...sums(entry), kind: text(entry["kind"]) };
    }),
  };
}

/** Null if nothing changed since the answer that `etag` came with. */
export async function getUsage(
  key: string,
  { zone, from, to }: Range,
  etag: string | null,
  signal: AbortSignal,
): Promise<{ readonly usage: Usage; readonly etag: string | null } | null> {
  const query: Record<string, string> = { zone, by: "day,bot,model,kind" };
  if (from !== null) query["from"] = from;
  if (to !== null) query["to"] = to;
  // Costs are fractions, which exact numbers refuse.
  const reply = await requestPlainIfChanged(
    RpcMethod.USAGE_GET,
    key,
    etag,
    MAX_BYTES,
    LIMIT_MS,
    signal,
    query,
  );
  return reply && { usage: usage(reply.value), etag: reply.etag };
}
