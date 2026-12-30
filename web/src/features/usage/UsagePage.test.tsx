import { create } from "@bufbuild/protobuf";
import { act, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { setLocale } from "../../i18n";
import type { Bot, ChatEvent } from "../connection";
import { changed } from "../connection/changes";
import type { Sums } from "./api";
import { UsagePage } from "./UsagePage";

const KEY = "fake-device-key-for-tests-only";
const BOTS: readonly Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Helper", sessionId: 12n },
];
const NOTHING: Sums = {
  runs: 0,
  incomplete: 0,
  input: null,
  cache_write: null,
  cache_read: null,
  output: null,
  reasoning: null,
  cost: null,
  unpriced: false,
};
const SOME: Sums = {
  runs: 3,
  incomplete: 0,
  input: 1_234_567,
  cache_write: 0,
  cache_read: null,
  output: 890,
  reasoning: null,
  cost: 0.42,
  unpriced: false,
};

function answer(total: Sums, fields: Record<string, unknown> = {}) {
  return {
    prices_as_of: "2026-12-30",
    total,
    unpriced: [],
    days: total.runs === 0 ? [] : [{ day: "2026-12-29", ...total }],
    bots: [],
    models: [],
    kinds: [],
    ...fields,
  };
}

interface Request {
  readonly query: URLSearchParams;
  readonly etag: string | null;
  readonly signal: AbortSignal | null | undefined;
}

/** What the engine answers next, and what it was asked. */
const engine = {
  reply: (): Response | Promise<Response> => Response.json(answer(SOME)),
  requests: [] as Request[],
};

const tagged = (body: unknown, etag: string) => () =>
  Response.json(body, { headers: { ETag: etag } });
const refuse = () => Response.json({ error: "unavailable" }, { status: 503 });

function visibility(state: DocumentVisibilityState) {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  act(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
}

beforeEach(() => {
  vi.useFakeTimers({ now: Date.UTC(2026, 11, 30, 12) });
  engine.reply = () => Response.json(answer(SOME));
  engine.requests = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    engine.requests.push({
      query: new URL(path, "https://engine.example.com").searchParams,
      etag: new Headers(init.headers).get("If-None-Match"),
      signal: init.signal,
    });
    return engine.reply();
  });
});

afterEach(async () => {
  vi.useRealTimers();
  await act(() => setLocale("en"));
});

function page(events: readonly ChatEvent[] = []) {
  return <UsagePage engineKey={KEY} online events={events} bots={BOTS} />;
}

const after = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

async function open() {
  const view = render(page());
  await after(0);
  return view;
}

function event(kind: string, cursor: bigint): ChatEvent {
  return create(EventSchema, { kind, cursor, sessionId: 11n, botId: 1n });
}

/** The number under `title` in the totals. */
function total(title: string): string | undefined {
  return (
    screen.getByText(title, { selector: "dt" }).nextElementSibling
      ?.textContent ?? undefined
  );
}

function rowOf(table: string, name: RegExp) {
  return within(
    within(screen.getByRole("region", { name: table })).getByRole("row", {
      name,
    }),
  );
}

describe("the numbers", () => {
  it("tell what is unknown from 0, in both languages", async () => {
    engine.reply = () =>
      Response.json(answer({ ...SOME, cost: null, output: 0 }));
    await open();
    expect(total("New input")).toBe("1.2M");
    expect(screen.getByText("1,234,567")).toBeInTheDocument();
    expect(total("Cache writes")).toBe("0");
    expect(total("Cache reads")).toBe("Unknown");
    expect(total("Output")).toBe("0");
    expect(total("Estimated cost")).toBe("Unknown");
    expect(screen.getByText(/at list price as of/)).toHaveTextContent(
      "Dec 30, 2026",
    );

    await act(() => setLocale("ko"));
    expect(total("캐시 쓰기")).toBe("0");
    expect(total("캐시 읽기")).toBe("모름");
    expect(total("예상 비용")).toBe("모름");
  });

  it.each([
    [0.42, false, "$0.42"],
    [0.004, false, "<$0.01"],
    [0, false, "$0.00"],
    [1234.5, true, "≥$1,234.50"],
    [0.004, true, ">$0.00"],
  ])("write a cost of %d, incomplete: %s", async (cost, unpriced, shown) => {
    engine.reply = () => Response.json(answer({ ...SOME, cost, unpriced }));
    await open();
    expect(total("Estimated cost")).toBe(shown);
  });

  it("name what is missing from them", async () => {
    engine.reply = () =>
      Response.json(
        answer(
          { ...SOME, incomplete: 2, unpriced: true },
          { unpriced: ["", "sample-new"] },
        ),
      );
    await open();
    expect(screen.getByText(/No known list price/)).toHaveTextContent(
      "Unknown model and sample-new",
    );
    expect(
      screen.getByText(/2 runs did not report everything/),
    ).toBeInTheDocument();
  });

  it("say nothing is missing when nothing is", async () => {
    await open();
    expect(screen.queryByText(/No known list price/)).toBeNull();
    expect(screen.queryByText(/did not report/)).toBeNull();
  });

  it("show an empty period as that", async () => {
    engine.reply = () => Response.json(answer(NOTHING));
    await open();
    expect(screen.getByText("Nothing used in this period.")).toBeVisible();
    expect(screen.queryByRole("table")).toBeNull();
  });
});

it("names twins, deleted bots, the engine itself and side calls", async () => {
  engine.reply = () =>
    Response.json(
      answer(SOME, {
        bots: [
          { id: 2, name: "Helper", deleted: false, ...SOME },
          { id: 9, name: "Old one", deleted: true, ...SOME },
          { id: null, name: null, deleted: false, ...SOME },
        ],
        kinds: [
          { kind: "chat", ...SOME },
          { kind: "side", ...SOME, runs: 0 },
        ],
      }),
    );
  await open();
  expect(rowOf("By bot", /^Helper \(2\)/)).toBeDefined();
  expect(rowOf("By bot", /^Old one/).getByText("Deleted")).toBeInTheDocument();
  expect(rowOf("By bot", /^Croffle itself/)).toBeDefined();
  expect(rowOf("By kind", /^Chats/).getAllByRole("cell")[1]).toHaveTextContent(
    /^3$/,
  );
  const side = rowOf("By kind", /^Summaries and web reading during a reply/);
  expect(side.getAllByRole("cell")[1]).toHaveTextContent("–");
});

describe("while it is open", () => {
  it("reads again shortly after a run ends and keeps the numbers on error", async () => {
    engine.reply = tagged(answer(SOME), '"1"');
    const { rerender } = await open();
    expect(engine.requests).toHaveLength(1);

    // Text of a reply still being written ends nothing.
    rerender(page([event("assistant_delta", 4n)]));
    await after(5_000);
    expect(engine.requests).toHaveLength(1);

    engine.reply = refuse;
    rerender(page([event("assistant", 5n)]));
    await after(1_000);
    expect(engine.requests).toHaveLength(1);
    await after(600);
    expect(engine.requests).toHaveLength(2);
    expect(engine.requests[1]?.etag).toBe('"1"');
    expect(screen.getByRole("alert")).toHaveTextContent("Could not refresh");
    expect(total("New input")).toBe("1.2M");

    engine.reply = tagged(answer({ ...SOME, input: 7 }), '"2"');
    act(() => {
      screen.getByRole("button", { name: "Try again" }).click();
    });
    await after(0);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(total("New input")).toBe("7");

    engine.reply = () => new Response(null, { status: 304 });
    await after(30_000);
    expect(engine.requests).toHaveLength(3);
    changed(KEY, [RpcMethod.USAGE_GET]);
    await after(0);
    expect(engine.requests).toHaveLength(4);
    expect(engine.requests[3]?.etag).toBe('"2"');
    expect(total("New input")).toBe("7");
  });

  it("rests while hidden and reads at once when shown again", async () => {
    const { rerender, unmount } = await open();
    visibility("hidden");
    rerender(page([event("ai_failed", 5n)]));
    await after(120_000);
    expect(engine.requests).toHaveLength(1);
    visibility("visible");
    await after(0);
    expect(engine.requests).toHaveLength(2);
    unmount();
    await after(120_000);
    expect(engine.requests).toHaveLength(2);
  });

  it("drops the answer for a period left meanwhile", async () => {
    let late: ((reply: Response) => void) | undefined;
    engine.reply = () =>
      new Promise((resolve) => {
        late = resolve;
      });
    await open();
    expect(engine.requests[0]?.query.get("from")).not.toBeNull();
    engine.reply = () => Response.json(answer({ ...SOME, input: 5 }));
    act(() => {
      screen.getByRole("tab", { name: "All" }).click();
    });
    await after(0);
    expect(engine.requests[0]?.signal?.aborted).toBe(true);
    expect(engine.requests[1]?.query.has("from")).toBe(false);
    late?.(Response.json(answer({ ...SOME, input: 6 })));
    await after(0);
    expect(total("New input")).toBe("5");
  });

  it("asks for the new day at local midnight, without periodic reads or the old tag", async () => {
    const midnight = new Date();
    midnight.setHours(24, 0, 0, 0);
    vi.setSystemTime(midnight.getTime() - 1_000);
    engine.reply = tagged(answer(SOME), '"1"');
    await open();
    const to = engine.requests[0]?.query.get("to");
    await after(1_001);
    const last = engine.requests.at(-1);
    expect(last?.query.get("to")).not.toBe(to);
    const first = engine.requests.find(
      ({ query }) => query.get("to") === last?.query.get("to"),
    );
    expect(first?.etag).toBeNull();
  });
});
