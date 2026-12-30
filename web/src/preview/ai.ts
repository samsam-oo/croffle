import type { BotModel } from "../features/connection";

/**
 * Design preview only: the made-up AI accounts and each bot's model order,
 * as `GET /api/ai` answers them. Changes stay until the frame reloads.
 */

interface PreviewStep {
  provider: string | null;
  account_id: number | null;
  model: string;
  effort?: string;
  fast?: boolean;
}

interface PreviewBotAi {
  bot_id: number;
  steps: readonly PreviewStep[];
}

/** A default model for a bot nothing answers, on top of `expected_steps`. */
interface PreviewDefault {
  bot_id: number;
  expected_steps: readonly PreviewStep[];
  default_model: { account_id: number; model: string };
}

const ACCOUNTS = [
  {
    id: 1,
    provider: "codex",
    label: "Work",
    status: "signed_in",
    last_check: 1_797_638_400,
    account_label: "designer@example.com",
  },
  {
    id: 2,
    provider: "claude",
    label: "Personal",
    status: "signed_out",
    last_check: null,
    account_label: null,
  },
  {
    id: 3,
    provider: "claude",
    label: "Studio",
    status: "signed_in",
    last_check: 1_797_638_400,
    account_label: null,
  },
  {
    id: 4,
    provider: "codex",
    label: "Spare",
    status: "signed_out",
    last_check: 1_797_638_400,
    account_label: null,
  },
];

/** No AI connected yet: the unbound Auto step. */
const UNBOUND: PreviewStep = { provider: null, account_id: null, model: "" };

/** Every bot's model order, by bot ID. */
let bots: readonly PreviewBotAi[] = [
  // Mixed providers, and the same account again with a smaller model.
  {
    bot_id: 1,
    steps: [
      {
        provider: "codex",
        account_id: 1,
        model: "sample-large",
        effort: "high",
        fast: true,
      },
      {
        provider: "claude",
        account_id: 3,
        model: "sample-deep",
        effort: "max",
      },
      { provider: "codex", account_id: 1, model: "sample-small" },
    ],
  },
  // Its only account is signed out.
  {
    bot_id: 2,
    steps: [{ provider: "claude", account_id: 2, model: "" }],
  },
  ...[3, 4, 5, 6].map((id) => ({ bot_id: id, steps: [UNBOUND] })),
];

/** Counts saved model orders, as the engine's settings events do. */
let revision = 0n;
const listeners = new Set<() => void>();

export function aiRevision(): bigint {
  return revision;
}

export function subscribeAi(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function aiState() {
  return { accounts: ACCOUNTS, bots };
}

/** Adds the newest bot, with the model chosen for it or no AI. */
export function addBotAi(id: number, choice?: BotModel): void {
  const account = ACCOUNTS.find((known) => known.id === choice?.accountId);
  const step =
    choice === undefined || account === undefined
      ? UNBOUND
      : {
          provider: account.provider,
          account_id: account.id,
          model: choice.model,
        };
  bots = [
    // Any with this ID or a later one are from before the bots were reset.
    ...bots.filter((bot) => bot.bot_id < id),
    { bot_id: id, steps: [step] },
  ];
}

function store(saved: PreviewBotAi): void {
  bots = bots.map((bot) => (bot.bot_id === saved.bot_id ? saved : bot));
  revision += 1n;
  for (const listener of listeners) listener();
}

/** The accounts a step tries, oldest first; none for the unbound one. */
function stepAccounts(step: PreviewStep) {
  return ACCOUNTS.filter((account) =>
    step.account_id === null
      ? account.provider === step.provider
      : account.id === step.account_id,
  );
}

/** Puts the default model first; null for a conflict. */
function setDefault({
  bot_id: botId,
  expected_steps: expected,
  default_model: { account_id: accountId, model },
}: PreviewDefault): unknown {
  const steps = bots.find((bot) => bot.bot_id === botId)?.steps ?? [];
  const account = ACCOUNTS.find((known) => known.id === accountId);
  if (
    account?.status !== "signed_in" ||
    // Steps here and in requests have their fields in the same order.
    JSON.stringify(steps) !== JSON.stringify(expected) ||
    steps.some((step) =>
      stepAccounts(step).some(({ status }) => status === "signed_in"),
    )
  ) {
    return null;
  }
  const saved: readonly PreviewStep[] = [
    { provider: account.provider, account_id: account.id, model },
    ...steps.flatMap((step) =>
      step.account_id === null
        ? stepAccounts(step).map(({ id, provider }) => ({
            provider,
            account_id: id,
            model: step.model,
            ...(step.effort === undefined ? {} : { effort: step.effort }),
          }))
        : [step],
    ),
  ];
  store({ bot_id: botId, steps: saved });
  return { ok: true, steps: saved };
}

/**
 * Saves the model order or the default model a settings request names, as
 * the engine does; null for a conflict.
 */
export function saveBotAi(body: BodyInit | null | undefined): unknown {
  if (typeof body !== "string") {
    return undefined;
  }
  const saved = JSON.parse(body) as PreviewBotAi | PreviewDefault;
  if ("default_model" in saved) {
    return setDefault(saved);
  }
  store(saved);
  return { ok: true };
}
