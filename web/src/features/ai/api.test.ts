import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import * as api from "./api";
import {
  BotAutosave,
  UNBOUND as UNBOUND_STEP,
  orderProblem,
  sameStep,
  shown,
} from "./botAutosave";
import {
  type KeptModels,
  type ModelOption,
  effortLabel,
  effortOptions,
  forgetModels,
  modelLabel,
  supportsFast,
  useFreshModels,
  useModels,
} from "./models";

const KEY = "ab".repeat(32);

/** Replies to every request with `reply`; returns the sent bodies. */
function serve(reply: unknown, status = 200): string[] {
  const bodies: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((_path: string, init: RequestInit) => {
      if (typeof init.body === "string") {
        bodies.push(init.body);
      }
      return Promise.resolve(
        new Response(JSON.stringify(reply), {
          status,
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
  return bodies;
}

/** Loads one bot with the steps `steps`. */
function loadSteps(steps: unknown): Promise<api.AiState> {
  serve({ accounts: [], bots: [{ bot_id: 1, steps }] });
  return api.getAi(KEY);
}

/** Loads one bot with one step of account 1 carrying `extra`. */
function load(extra: Record<string, unknown>): Promise<api.AiState> {
  return loadSteps([
    { provider: "codex", account_id: 1, model: "model-a", ...extra },
  ]);
}

const UNBOUND = { provider: null, account_id: null, model: "" };

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("step effort and Fast mode", () => {
  it("reads an absent effort and Fast mode as Auto and off", async () => {
    const [step] = (await load({})).bots[0]?.steps ?? [];
    expect(step).toEqual({ provider: "codex", accountId: 1, model: "model-a" });
    expect(step && "effort" in step).toBe(false);
    expect(step && "fast" in step).toBe(false);
  });

  it("reads any level shaped like one and Fast mode on a named model", async () => {
    const state = await load({ effort: "deep-think_2", fast: true });
    expect(state.bots[0]?.steps[0]).toMatchObject({
      effort: "deep-think_2",
      fast: true,
    });
    const [off] = (await load({ fast: false })).bots[0]?.steps ?? [];
    expect(off && "fast" in off).toBe(false);
  });

  it.each([
    { effort: null },
    { effort: "" },
    { effort: "High" },
    { effort: "a b" },
    { effort: `a${"b".repeat(32)}` },
    { effort: 3 },
    { fast: null },
    { fast: "true" },
    { fast: 1 },
    { model: "", fast: true },
  ])("refuses a step with %o", async (extra) => {
    await expect(load(extra)).rejects.toMatchObject({ code: "invalid" });
  });

  it("keeps the account and model duplicate rule whatever the effort", async () => {
    await expect(
      loadSteps([
        { provider: "codex", account_id: 1, model: "model-a" },
        { provider: "codex", account_id: 1, model: "model-a", effort: "low" },
      ]),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("writes an effort and Fast mode only when set", async () => {
    const bodies = serve({ ok: true });
    await api.saveBotAi(KEY, {
      botId: 1,
      steps: [
        {
          provider: "codex",
          accountId: 1,
          model: "model-a",
          effort: "max",
          fast: true,
        },
        { provider: "codex", accountId: 1, model: "", effort: "", fast: false },
        {
          provider: "codex",
          accountId: 1,
          model: "model-b",
          effort: undefined,
        },
      ],
    });
    expect(bodies).toEqual([
      '{"bot_id":1,"steps":[' +
        '{"provider":"codex","account_id":1,"model":"model-a","effort":"max","fast":true},' +
        '{"provider":"codex","account_id":1,"model":""},' +
        '{"provider":"codex","account_id":1,"model":"model-b"}]}',
    ]);
  });
});

describe("helper model", () => {
  it("reads and writes the account and model, or Automatic", async () => {
    serve({ account_id: null, model: "" });
    await expect(api.getHelperModel(KEY)).resolves.toEqual({
      accountId: null,
      model: "",
    });
    const bodies = serve({ account_id: 3, model: "model-a" });
    await expect(
      api.saveHelperModel(KEY, { accountId: 3, model: "model-a" }),
    ).resolves.toEqual({ accountId: 3, model: "model-a" });
    expect(bodies).toEqual(['{"account_id":3,"model":"model-a"}']);
  });

  it.each([
    { model: "" },
    { account_id: 0, model: "" },
    { account_id: 3 },
    { account_id: 3, model: "not a model" },
    { account_id: null, model: "model-a" },
  ])("refuses %o", async (reply) => {
    serve(reply);
    await expect(api.getHelperModel(KEY)).rejects.toMatchObject({
      code: "invalid",
    });
  });
});

describe("unbound Auto step", () => {
  it("reads the unbound step as a step without provider or account", async () => {
    const state = await loadSteps([UNBOUND]);
    expect(state.bots[0]?.steps).toEqual([
      { provider: null, accountId: null, model: "" },
    ]);
    const unfast = await loadSteps([{ ...UNBOUND, fast: false }]);
    const [off] = unfast.bots[0]?.steps ?? [];
    expect(off && "fast" in off).toBe(false);
  });

  it.each([
    { account_id: 1 },
    { model: "model-a" },
    { effort: "high" },
    { effort: "" },
    { fast: true },
  ])("refuses an unbound step with %o", async (extra) => {
    const steps = [{ ...UNBOUND, ...extra }];
    await expect(loadSteps(steps)).rejects.toMatchObject({ code: "invalid" });
  });

  it("refuses an unbound step beside others, and a bot without steps", async () => {
    await expect(
      loadSteps([
        UNBOUND,
        { provider: "codex", account_id: 1, model: "model-a" },
      ]),
    ).rejects.toMatchObject({ code: "invalid" });
    await expect(loadSteps([])).rejects.toMatchObject({ code: "invalid" });
    serve({ accounts: [], bots: [{ bot_id: 1 }] });
    await expect(api.getAi(KEY)).rejects.toMatchObject({ code: "invalid" });
  });

  it("writes the unbound step bare and never sends an empty order", async () => {
    const bodies = serve({ ok: true });
    await api.saveBotAi(KEY, {
      botId: 1,
      // Leftover tuning of an unbound step never reaches the wire.
      steps: [{ provider: null, accountId: null, model: "", effort: "high" }],
    });
    await expect(api.saveBotAi(KEY, { botId: 1, steps: [] })).rejects.toThrow(
      api.RequestError,
    );
    await expect(
      api.saveBotAi(KEY, {
        botId: 1,
        steps: [
          { provider: null, accountId: null, model: "" },
          { provider: "codex", accountId: 1, model: "model-a" },
        ],
      }),
    ).rejects.toMatchObject({ code: "invalid" });
    expect(bodies).toEqual([
      '{"bot_id":1,"steps":[{"provider":null,"account_id":null,"model":""}]}',
    ]);
  });
});

describe("setDefaultModel", () => {
  /** The order the dialog shows: signed-out steps, one of them tuned. */
  const SHOWN: api.BotAi = {
    botId: 2,
    steps: [
      {
        provider: "claude",
        accountId: 6,
        model: "model-b",
        effort: "max",
        fast: true,
      },
      { provider: "claude", accountId: 4, model: "", effort: "", fast: false },
    ],
  };
  const SHOWN_WIRE = [
    {
      provider: "claude",
      account_id: 6,
      model: "model-b",
      effort: "max",
      fast: true,
    },
    { provider: "claude", account_id: 4, model: "" },
  ];
  const PICKED = { provider: "codex", account_id: 3, model: "model-a" };

  it("sends the choice with the order it was made on, and answers the engine's", async () => {
    // The engine's order is the answer, also where it is not what was shown.
    const bodies = serve({
      ok: true,
      steps: [PICKED, { ...SHOWN_WIRE[0], fast: false }],
    });
    await expect(
      api.setDefaultModel(KEY, SHOWN, { accountId: 3, model: "model-a" }),
    ).resolves.toEqual({
      botId: 2,
      steps: [
        { provider: "codex", accountId: 3, model: "model-a" },
        { provider: "claude", accountId: 6, model: "model-b", effort: "max" },
      ],
    });
    expect(bodies.map((body) => JSON.parse(body) as unknown)).toEqual([
      {
        bot_id: 2,
        expected_steps: SHOWN_WIRE,
        default_model: { account_id: 3, model: "model-a" },
      },
    ]);
  });

  it("sends the unbound step bare and Auto as an empty model", async () => {
    const bodies = serve({ ok: true, steps: [{ ...PICKED, model: "" }] });
    await api.setDefaultModel(
      KEY,
      { botId: 2, steps: [{ provider: null, accountId: null, model: "" }] },
      { accountId: 3, model: "" },
    );
    expect(bodies.map((body) => JSON.parse(body) as unknown)).toEqual([
      {
        bot_id: 2,
        expected_steps: [UNBOUND],
        default_model: { account_id: 3, model: "" },
      },
    ]);
  });

  it.each([
    { ok: true },
    { ok: false, steps: [PICKED] },
    { steps: [PICKED] },
    { ok: true, steps: [] },
    { ok: true, steps: [PICKED, PICKED] },
    { ok: true, steps: [PICKED, UNBOUND] },
    // Not the default asked for.
    { ok: true, steps: SHOWN_WIRE },
  ])("never takes %o for a saved order", async (reply) => {
    serve(reply);
    await expect(
      api.setDefaultModel(KEY, SHOWN, { accountId: 3, model: "model-a" }),
    ).rejects.toMatchObject({ code: "invalid" });
  });

  it("passes on that the order changed meanwhile", async () => {
    const bodies = serve({ error: "conflict" }, 409);
    await expect(
      api.setDefaultModel(KEY, SHOWN, { accountId: 3, model: "model-a" }),
    ).rejects.toMatchObject({ code: "conflict", status: 409 });
    expect(bodies).toHaveLength(1);
  });

  it("gives up on an engine that never answers after 12 seconds, asking once", async () => {
    vi.useFakeTimers();
    try {
      // Fake timers do not reach the browser's own timeout signal.
      vi.spyOn(AbortSignal, "timeout").mockImplementation((ms) => {
        const limit = new AbortController();
        setTimeout(() => {
          limit.abort();
        }, ms);
        return limit.signal;
      });
      const send = vi.fn(
        (_path: string, init: RequestInit) =>
          new Promise<Response>((_resolve, reject) => {
            init.signal?.addEventListener("abort", () => {
              reject(new DOMException("timed out", "TimeoutError"));
            });
          }),
      );
      vi.stubGlobal("fetch", send);
      const failed = vi.fn();
      api
        .setDefaultModel(KEY, SHOWN, { accountId: 3, model: "model-a" })
        .catch(failed);
      await vi.advanceTimersByTimeAsync(11_999);
      expect(failed).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(1);
      expect(failed).toHaveBeenCalledOnce();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(send).toHaveBeenCalledOnce();
    } finally {
      vi.useRealTimers();
    }
  });
});

/** A synthetic model as the engine reports it. */
function wireModel(extra: Record<string, unknown> = {}) {
  return {
    id: "model-a",
    label: "Model A",
    efforts: ["low", "high"],
    fast: true,
    default: false,
    ...extra,
  };
}

describe("getModels", () => {
  it("asks for the account's models and reads them", async () => {
    const bodies = serve({
      models: [
        wireModel(),
        wireModel({
          id: "model-b",
          label: "Model B · smaller",
          efforts: [],
          fast: false,
          default: true,
        }),
      ],
    });
    expect(await api.getModels(KEY, 4)).toEqual([
      {
        id: "model-a",
        label: "Model A",
        efforts: ["low", "high"],
        fast: true,
        default: false,
      },
      {
        id: "model-b",
        label: "Model B · smaller",
        efforts: [],
        fast: false,
        default: true,
      },
    ]);
    expect(bodies).toEqual(['{"account_id":4}']);
  });

  it("reads an empty list", async () => {
    serve({ models: [] });
    expect(await api.getModels(KEY, 1)).toEqual([]);
  });

  it.each([
    { id: "" },
    { id: "a b" },
    { id: 3 },
    { label: "" },
    { label: "A\u0000B" },
    { label: "A\u202eB" },
    { label: "x".repeat(129) },
    { efforts: ["low", "low"] },
    { efforts: ["High"] },
    { efforts: [""] },
    { efforts: "low" },
    { efforts: Array.from({ length: 33 }, (_, index) => `e${String(index)}`) },
    { fast: "yes" },
    { fast: undefined },
    { default: null },
  ])("refuses a model with %o", async (extra) => {
    serve({ models: [wireModel(extra)] });
    await expect(api.getModels(KEY, 1)).rejects.toMatchObject({
      code: "invalid",
    });
  });

  it("refuses repeated IDs, two defaults, too many models, or no list", async () => {
    for (const reply of [
      { models: [wireModel(), wireModel({ label: "Again" })] },
      {
        models: [
          wireModel({ default: true }),
          wireModel({ id: "model-b", default: true }),
        ],
      },
      {
        models: Array.from({ length: 257 }, (_, index) =>
          wireModel({ id: `m${String(index)}` }),
        ),
      },
      {},
      { models: null },
    ]) {
      serve(reply);
      await expect(api.getModels(KEY, 1)).rejects.toMatchObject({
        code: "invalid",
      });
    }
  });

  it("passes on the engine's refusal", async () => {
    serve({ error: "unavailable" }, 503);
    await expect(api.getModels(KEY, 1)).rejects.toMatchObject({
      code: "unavailable",
    });
  });
});

const CATALOG: readonly ModelOption[] = [
  {
    id: "model-a",
    label: "Model A",
    efforts: ["low", "high"],
    fast: true,
    default: false,
  },
  {
    id: "model-b",
    label: "Model B",
    efforts: ["minimal"],
    fast: false,
    default: true,
  },
];

describe("catalog helpers", () => {
  it("offers a model's own levels, and Auto its default's", () => {
    expect(effortOptions(CATALOG, "model-a")).toEqual(["low", "high"]);
    expect(effortOptions(CATALOG, "")).toEqual(["minimal"]);
    expect(effortOptions(CATALOG, "custom")).toEqual([]);
    expect(effortOptions(CATALOG, "constructor")).toEqual([]);
    expect(effortOptions(null, "model-a")).toEqual([]);
    // Without a reported default, Auto offers no levels.
    expect(effortOptions(CATALOG.slice(0, 1), "")).toEqual([]);
  });

  it("has Fast mode only on a named model the CLI reports it for", () => {
    expect(supportsFast(CATALOG, "model-a")).toBe(true);
    expect(supportsFast(CATALOG, "model-b")).toBe(false);
    expect(supportsFast(CATALOG, "custom")).toBe(false);
    expect(supportsFast(null, "model-a")).toBe(false);
    // Auto runs the default, but its Fast mode is never claimed.
    expect(
      supportsFast(
        CATALOG.map((option) => ({ ...option, default: option.fast })),
        "",
      ),
    ).toBe(false);
  });

  it("names Auto, reported models, and other IDs as they are", () => {
    expect(modelLabel(CATALOG, "")).toBe("Auto");
    expect(modelLabel(null, "")).toBe("Auto");
    expect(modelLabel(CATALOG, "model-b")).toBe("Model B");
    expect(modelLabel(CATALOG, "custom-1")).toBe("custom-1");
    expect(modelLabel(null, "model-b")).toBe("model-b");
  });

  it("names Auto and any level without a list of names", () => {
    expect(effortLabel("")).toBe("Auto");
    expect(effortLabel("high")).toBe("High");
    expect(effortLabel("xhigh")).toBe("Xhigh");
    expect(effortLabel("deep-think")).toBe("Deep think");
    expect(effortLabel("a__b")).toBe("A b");
  });
});

function account(
  id: number,
  provider: api.Provider,
  status: api.AccountStatus = "signed_in",
): api.Account {
  return {
    id,
    provider,
    label: `Account ${String(id)}`,
    status,
    lastCheck: null,
    accountLabel: null,
  };
}

/**
 * Answers each `/api/ai/models` request only when the test says so;
 * returns the account ids asked for and a function settling account `id`.
 */
function serveModels() {
  const asked: number[] = [];
  const waiting = new Map<number, (reply: Response) => void>();
  vi.stubGlobal(
    "fetch",
    vi.fn((_path: string, init: RequestInit) => {
      const { account_id: accountId } = JSON.parse(init.body as string) as {
        account_id: number;
      };
      asked.push(accountId);
      return new Promise<Response>((resolve) => {
        waiting.set(accountId, resolve);
      });
    }),
  );
  const answer = (accountId: number, reply: unknown, status = 200) => {
    act(() => {
      waiting.get(accountId)?.(
        new Response(JSON.stringify(reply), {
          status,
          headers: { "Content-Type": "application/json" },
        }),
      );
    });
  };
  return { asked, answer };
}

describe("useModels", () => {
  const ACCOUNTS = [
    account(1, "claude", "signed_out"),
    account(2, "claude"),
    account(3, "codex"),
  ];

  it("asks once per account for every picker and shares the answer", async () => {
    const { asked, answer } = serveModels();
    const first = renderHook(() => useModels(KEY, ACCOUNTS, "claude", 2));
    const second = renderHook(() => useModels(KEY, ACCOUNTS, "claude", null));
    expect(first.result.current).toBeNull();
    expect(second.result.current).toBeNull();
    answer(2, { models: [wireModel()] });
    await waitFor(() => {
      expect(first.result.current).toHaveLength(1);
    });
    expect(second.result.current).toBe(first.result.current);
    expect(asked).toEqual([2]);
    first.unmount();
    second.unmount();
  });

  it("refreshes an already open picker and shares one fresh probe", async () => {
    const { asked, answer } = serveModels();
    const chat = renderHook(() => useModels(KEY, ACCOUNTS, "codex", 3));
    answer(3, { models: [wireModel()] });
    await waitFor(() => {
      expect(chat.result.current?.[0]?.id).toBe("model-a");
    });

    const first = renderHook(() => useFreshModels(KEY, ACCOUNTS[2]));
    const second = renderHook(() => useFreshModels(KEY, ACCOUNTS[2]));
    expect(first.result.current.models).toBeNull();
    expect(chat.result.current?.[0]?.id).toBe("model-a");
    expect(asked).toEqual([3, 3]);
    answer(3, { models: [wireModel({ id: "model-new" })] });
    await waitFor(() => {
      expect(chat.result.current?.[0]?.id).toBe("model-new");
    });
    expect(first.result.current.models).toBe(chat.result.current);
    expect(second.result.current.models).toBe(chat.result.current);
    first.unmount();
    second.unmount();
    chat.unmount();
  });

  it("never shows the previous account's models after a switch", async () => {
    const { asked, answer } = serveModels();
    const hook = renderHook(
      ({ accountId }: { accountId: number }) =>
        useModels(KEY, ACCOUNTS, null, accountId),
      { initialProps: { accountId: 2 } },
    );
    answer(2, { models: [wireModel()] });
    await waitFor(() => {
      expect(hook.result.current).toHaveLength(1);
    });
    hook.rerender({ accountId: 3 });
    expect(hook.result.current).toBeNull();
    answer(3, { models: [] });
    await waitFor(() => {
      expect(hook.result.current).toEqual([]);
    });
    expect(asked).toEqual([2, 3]);
    hook.unmount();
  });

  it("asks nothing for an unbound step, a signed-out account, or another provider's", () => {
    const { asked } = serveModels();
    for (const [provider, accountId] of [
      [null, null],
      [null, 1],
      ["claude", 1],
      ["codex", 2],
    ] as const) {
      const hook = renderHook(() =>
        useModels(KEY, ACCOUNTS, provider, accountId),
      );
      expect(hook.result.current).toEqual([]);
      hook.unmount();
    }
    expect(asked).toEqual([]);
  });

  it("reads a refusal as unavailable, and asks again once no picker kept it", async () => {
    const { asked, answer } = serveModels();
    const hook = renderHook(() => useModels(KEY, ACCOUNTS, "codex", null));
    answer(3, { error: "unavailable" }, 503);
    await waitFor(() => {
      expect(hook.result.current).toEqual([]);
    });
    hook.unmount();
    // The entry goes once the last picker has gone; nothing asks meanwhile.
    expect(asked).toEqual([3]);
    await act(() => Promise.resolve());
    const again = renderHook(() => useModels(KEY, ACCOUNTS, "codex", 3));
    expect(again.result.current).toBeNull();
    expect(asked).toEqual([3, 3]);
    again.unmount();
  });

  it("asks again after a failure on a new check of the account, not on a re-render", async () => {
    const { asked, answer } = serveModels();
    const hook = renderHook(
      ({ accounts }: { accounts: readonly api.Account[] }) =>
        useModels(KEY, accounts, "codex", 3),
      { initialProps: { accounts: ACCOUNTS } },
    );
    answer(3, { error: "unavailable" }, 503);
    await waitFor(() => {
      expect(hook.result.current).toEqual([]);
    });
    hook.rerender({ accounts: [...ACCOUNTS] });
    expect(hook.result.current).toEqual([]);
    expect(asked).toEqual([3]);
    const checked = ACCOUNTS.map((entry) => ({ ...entry, lastCheck: 1 }));
    hook.rerender({ accounts: checked });
    expect(hook.result.current).toBeNull();
    answer(3, { models: [wireModel()] });
    await waitFor(() => {
      expect(hook.result.current).toHaveLength(1);
    });
    expect(asked).toEqual([3, 3]);
    hook.unmount();
  });

  it("asks again after a failure for a newly shown picker", async () => {
    const { asked, answer } = serveModels();
    const first = renderHook(() => useModels(KEY, ACCOUNTS, "codex", 3));
    answer(3, { error: "unavailable" }, 503);
    await waitFor(() => {
      expect(first.result.current).toEqual([]);
    });
    const second = renderHook(() => useModels(KEY, ACCOUNTS, "codex", 3));
    expect(asked).toEqual([3, 3]);
    expect(second.result.current).toBeNull();
    answer(3, { models: [wireModel()] });
    await waitFor(() => {
      expect(second.result.current).toHaveLength(1);
    });
    // Both pickers share the new answer.
    expect(first.result.current).toBe(second.result.current);
    first.unmount();
    second.unmount();
  });

  it("starts from the kept models only where they are passed, until a failure", async () => {
    const { answer } = serveModels();
    const kept: KeptModels = new Map();
    const show = () =>
      renderHook(() => useModels(KEY, ACCOUNTS, "codex", 3, kept));
    const first = show();
    expect(first.result.current).toBeNull();
    answer(3, { models: [wireModel()] });
    await waitFor(() => {
      expect(first.result.current).toHaveLength(1);
    });
    first.unmount();
    await act(() => Promise.resolve());

    const again = show();
    expect(again.result.current).toHaveLength(1);
    // A picker outside does not see them.
    const outside = renderHook(() => useModels(KEY, ACCOUNTS, "codex", 3));
    expect(outside.result.current).toBeNull();
    answer(3, { error: "unavailable" }, 503);
    await waitFor(() => {
      expect(again.result.current).toEqual([]);
    });

    // Asking again after the failure does not bring the old ones back.
    const retry = show();
    expect(retry.result.current).toBeNull();
    expect(again.result.current).toBeNull();
    for (const hook of [again, outside, retry]) {
      hook.unmount();
    }
  });

  it("forgets the kept models of an account signed out or in as someone else", async () => {
    const as = (accountLabel: string | null): api.Account[] => [
      { ...account(3, "codex"), accountLabel },
    ];
    const { answer } = serveModels();
    const kept: KeptModels = new Map();
    const show = (accounts: readonly api.Account[]) =>
      renderHook(() => useModels(KEY, accounts, "codex", 3, kept));
    const first = show(as("a@example.test"));
    answer(3, { models: [wireModel()] });
    await waitFor(() => {
      expect(first.result.current).toHaveLength(1);
    });
    first.unmount();
    await act(() => Promise.resolve());

    const other = show(as("b@example.test"));
    expect(other.result.current).toBeNull();
    other.unmount();
    await act(() => Promise.resolve());

    forgetModels(kept, as("a@example.test"));
    expect(kept.size).toBe(1);
    forgetModels(kept, [account(3, "codex", "signed_out")]);
    expect(kept.size).toBe(0);
  });
});

describe("autosave of effort and Fast mode", () => {
  const ACCOUNTS = [account(1, "codex")];
  const KNOWN = new Map(ACCOUNTS.map((entry) => [entry.id, entry]));
  /** Account 1's synthetic models: one with Fast mode, two without. */
  const MODELS: readonly ModelOption[] = [
    ...CATALOG,
    {
      id: "model-c",
      label: "Model C",
      efforts: ["low", "high"],
      fast: false,
      default: false,
    },
  ];
  const base: api.AiStep = {
    provider: "codex",
    accountId: 1,
    model: "model-a",
  };
  let autosave: BotAutosave;
  let bodies: string[];

  beforeEach(() => {
    bodies = serve({ ok: true });
    autosave = new BotAutosave(KEY);
    autosave.sync({ accounts: ACCOUNTS, bots: [{ botId: 1, steps: [base] }] });
  });

  it("treats Auto and Fast off alike however they are held", () => {
    autosave.change(1, [{ ...base, effort: "", fast: false }]);
    expect(autosave.getSnapshot().edits.get(1)?.dirty).toBeNull();
    expect(bodies).toEqual([]);
  });

  it("writes an effort-only change", () => {
    autosave.change(1, [{ ...base, effort: "high" }]);
    expect(autosave.getSnapshot().edits.get(1)?.sending?.steps).toEqual([
      { ...base, effort: "high" },
    ]);
  });

  it("identifies steps by account and model, not effort", () => {
    expect(sameStep(base, { ...base, effort: "low", fast: true })).toBe(true);
  });

  it("drops an effort and Fast mode the new model does not offer", () => {
    const tuned = { ...base, effort: "high", fast: true };
    autosave.change(1, [tuned]);
    autosave.editModel(1, 0, tuned, "model-b", MODELS);
    autosave.commitModel("enter");
    const step = autosave.getSnapshot().edits.get(1)?.dirty?.[0];
    expect(step?.model).toBe("model-b");
    expect(step?.effort).toBeUndefined();
    expect(step?.fast).toBe(false);
  });

  it("keeps the effort and drops Fast mode when the new model lacks it", () => {
    const tuned = { ...base, effort: "high", fast: true };
    autosave.change(1, [tuned]);
    autosave.editModel(1, 0, tuned, "model-c", MODELS);
    autosave.commitModel("enter");
    expect(autosave.getSnapshot().edits.get(1)?.dirty?.[0]).toMatchObject({
      model: "model-c",
      effort: "high",
      fast: false,
    });
  });

  it("names a malformed effort and Fast mode on Auto", () => {
    expect(orderProblem([{ ...base, effort: "Extreme" }], KNOWN)).toBe(
      "Effort 1: choose an effort.",
    );
    expect(orderProblem([{ ...base, model: "", fast: true }], KNOWN)).toBe(
      "Fast mode 1: choose a model first.",
    );
    // Which levels and Fast modes a model has is the CLI's to say.
    expect(
      orderProblem([{ ...base, effort: "persistent", fast: true }], KNOWN),
    ).toBeNull();
  });

  it("never writes an empty order and shows the unbound step instead", () => {
    autosave.change(1, []);
    expect(autosave.getSnapshot().edits.get(1)).toBeUndefined();
    expect(bodies).toEqual([]);
    expect(shown({ botId: 1, steps: [] }, undefined, KNOWN).steps).toEqual([
      UNBOUND_STEP,
    ]);
    expect(orderProblem([], KNOWN)).not.toBeNull();
    expect(orderProblem([UNBOUND_STEP], KNOWN)).toBeNull();
    expect(orderProblem([UNBOUND_STEP, base], KNOWN)).not.toBeNull();
  });
});
