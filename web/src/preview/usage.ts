import type { BotSums, KindSums, ModelSums, Sums } from "../features/usage/api";

/**
 * Design preview only: made-up token use of the last 200 days, as `/api/usage`
 * answers it. The query `usage=empty` has none, `usage=failed` never loads and
 * `usage=stale` fails from three seconds after the start.
 */

/** Read once, before the app cleans the address. */
const START = new URLSearchParams(window.location.search).get("usage");
const DAYS = 200;
const DAY_MS = 86_400_000;

interface Run {
  readonly bot: Pick<BotSums, "id" | "name" | "deleted">;
  readonly provider: string;
  readonly model: string;
  readonly kind: string;
  /** Million tokens a day. */
  readonly size: number;
  /** Dollars for a million tokens, or null without a price. */
  readonly price: number | null;
}

const own = (id: number, name: string, deleted = false) => ({
  id,
  name,
  deleted,
});
const RUNS: readonly Run[] = [
  {
    bot: own(1, "Juniper"),
    provider: "claude",
    model: "claude-sample-large",
    kind: "chat",
    size: 4.2,
    price: 1.4,
  },
  {
    bot: own(1, "Juniper"),
    provider: "claude",
    model: "claude-sample-large",
    kind: "side",
    size: 0.3,
    price: 4,
  },
  {
    bot: own(2, "Maple"),
    provider: "codex",
    model: "gpt-sample-deep",
    kind: "scheduled",
    size: 1.6,
    price: 0.8,
  },
  {
    bot: own(3, "Atlas"),
    provider: "codex",
    model: "",
    kind: "group",
    size: 0.2,
    price: null,
  },
  {
    bot: own(90, "Old Research Assistant", true),
    provider: "claude",
    model: "claude-sample-preview",
    kind: "compaction",
    size: 0.05,
    price: null,
  },
  {
    bot: { id: null, name: null, deleted: false },
    provider: "claude",
    model: "claude-sample-small",
    kind: "helper",
    size: 0.002,
    price: 0.6,
  },
];

const plus = (a: number | null, b: number | null) =>
  a === null ? b : b === null ? a : a + b;

function sum(all: readonly Sums[]): Sums {
  return all.reduce(
    (a, b) => ({
      runs: a.runs + b.runs,
      incomplete: a.incomplete + b.incomplete,
      input: plus(a.input, b.input),
      cache_write: plus(a.cache_write, b.cache_write),
      cache_read: plus(a.cache_read, b.cache_read),
      output: plus(a.output, b.output),
      reasoning: plus(a.reasoning, b.reasoning),
      cost: plus(a.cost, b.cost),
      unpriced: a.unpriced || b.unpriced,
    }),
    {
      runs: 0,
      incomplete: 0,
      input: null,
      cache_write: null,
      cache_read: null,
      output: null,
      reasoning: null,
      cost: null,
      unpriced: false,
    },
  );
}

/** What `run` used `back` days ago, the same after every reload. */
function used(run: Run, back: number): Sums {
  const wave = 0.55 + 0.45 * Math.sin(back * 1.7 + run.size * 9);
  const tokens = Math.round(run.size * 1_000_000 * wave) + 137;
  const claude = run.provider === "claude";
  return {
    runs: run.kind === "side" ? 0 : 1 + Math.round(wave * 12),
    incomplete: run.kind === "scheduled" && back % 9 === 4 ? 1 : 0,
    input: Math.round(tokens * 0.07),
    cache_write: claude ? Math.round(tokens * 0.12) : null,
    cache_read: Math.round(tokens * 0.76),
    output: Math.round(tokens * 0.05),
    reasoning: claude ? null : Math.round(tokens * 0.02),
    cost: run.price === null ? null : (tokens / 1_000_000) * run.price,
    unpriced: run.price === null,
  };
}

interface Entry {
  readonly day: string;
  readonly run: Run;
  readonly sums: Sums;
}

let made: readonly Entry[] | undefined;
const LOADED = Date.now();

function fixtures(zone: string): readonly Entry[] {
  const now = Date.now();
  return Array.from({ length: DAYS }, (_, back) => back)
    .filter((back) => back % 6 !== 3)
    .reverse()
    .flatMap((back) => {
      const day = new Date(now - back * DAY_MS).toLocaleDateString("sv-SE", {
        timeZone: zone,
      });
      return RUNS.map((run) => ({ day, run, sums: used(run, back) }));
    });
}

function grouped<T extends object>(
  entries: readonly Entry[],
  of: (entry: Entry) => T,
): (Sums & T)[] {
  const groups = new Map<string, Sums[]>();
  for (const entry of entries) {
    const key = JSON.stringify(of(entry));
    const group = groups.get(key);
    if (group === undefined) groups.set(key, [entry.sums]);
    else group.push(entry.sums);
  }
  return [...groups].map(([key, members]) => ({
    ...(JSON.parse(key) as T),
    ...sum(members),
  }));
}

const dearest = (a: Sums, b: Sums) => (b.cost ?? -1) - (a.cost ?? -1);

/** Answers `GET /api/usage`; undefined for what the preview refuses. */
export function usage(method: string, query: URLSearchParams): unknown {
  if (
    method !== "GET" ||
    START === "failed" ||
    (START === "stale" && Date.now() - LOADED > 3_000)
  ) {
    return undefined;
  }
  made ??= START === "empty" ? [] : fixtures(query.get("zone") ?? "UTC");
  const from = query.get("from") ?? "";
  const to = query.get("to") ?? "9999";
  const entries = made.filter(({ day }) => from <= day && day <= to);
  const models: readonly ModelSums[] = grouped(entries, ({ run }) => ({
    provider: run.provider,
    model: run.model,
  })).sort(dearest);
  const kinds: readonly KindSums[] = grouped(entries, ({ run }) => ({
    kind: run.kind,
  })).sort(dearest);
  return {
    prices_as_of: "2026-12-30",
    total: sum(entries.map(({ sums }) => sums)),
    unpriced: models
      .filter(({ unpriced }) => unpriced)
      .map(({ model }) => model)
      .sort(),
    days: grouped(entries, ({ day }) => ({ day })),
    bots: grouped(entries, ({ run }) => run.bot).sort(dearest),
    models,
    kinds,
  };
}
