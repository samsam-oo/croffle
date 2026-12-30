import { useState } from "react";

import type { Bot, ModelOverride } from "../connection";
import { selectionFeedback } from "../../haptics";
import {
  getModels,
  type Account,
  type AccountProvider,
  type AiState,
  type AiStep,
  type BotAi,
  type Provider,
} from "./api";
import { ChatAccountPicker } from "./ChatAccountPicker";
import { EffortPicker } from "./EffortPicker";
import { FastToggle } from "./FastToggle";
import { effortOptions, supportsFast, type ModelOption } from "./models";

/** What a choice other than the saved one is told to be. */
const CHAT_ONLY = "This chat only";

/**
 * What one chat picked instead of the bot's saved choice. Without `model`
 * it follows the saved step of the account that answers (its base) and
 * changes only effort or Fast mode. With `model` (empty for Auto) it pins
 * `accountId`: the chat's messages run that model on that account only.
 * An absent effort or Fast mode follows what the model has without a chat
 * choice; an empty effort is an explicit Auto.
 */
export interface ChatPick {
  /** The provider of `accountId`. */
  readonly provider: Provider;
  /** The pinned account with `model`; the base account without it. */
  readonly accountId: number;
  /** The account that answered by default when picked; the pick ends once another does. */
  readonly baseAccountId: number;
  /** That account's saved model when picked; a pick without `model` ends if it changes. */
  readonly savedModel: string;
  readonly model?: string;
  readonly effort?: string;
  readonly fast?: boolean;
}

/** A pick held for one chat of one engine. */
interface Held {
  readonly engineKey: string;
  readonly sessionId: bigint;
  readonly botId: number;
  readonly pick: ChatPick;
}

/**
 * Picks for single chats, kept in this page's memory only: never saved,
 * never shown to another device, sent only with the chat's own messages.
 */
export interface ChatModels {
  /** The pick for `bot`'s chat while it still applies. */
  readonly get: (bot: Bot) => ChatPick | undefined;
  /** Picks for `bot`'s chat, or follows the saved choice again (null). */
  readonly set: (bot: Bot, pick: ChatPick | null) => void;
}

/** What a pick is made against: its account and the default it changes. */
type Base = Pick<
  ChatPick,
  "provider" | "accountId" | "baseAccountId" | "savedModel"
>;

/** The pick with only the fields that are set; null when none is. */
function compose(
  base: Base,
  model: string | undefined,
  effort: string | undefined,
  fast: boolean | undefined,
): ChatPick | null {
  if (model === undefined && effort === undefined && fast === undefined) {
    return null;
  }
  return {
    provider: base.provider,
    accountId: base.accountId,
    baseAccountId: base.baseAccountId,
    savedModel: base.savedModel,
    ...(model === undefined ? {} : { model }),
    ...(effort === undefined ? {} : { effort }),
    ...(fast === undefined ? {} : { fast }),
  };
}

/** The account that answers `choice` by default, its step, and its place. */
function baseOf(
  state: AiState,
  choice: BotAi,
): { account: Account; step: AiStep; index: number } | null {
  for (const [index, step] of choice.steps.entries()) {
    if (step.provider === null) continue;
    const account =
      step.accountId === null
        ? state.accounts
            .filter(
              (entry) =>
                entry.provider === step.provider &&
                entry.status === "signed_in",
            )
            .sort((a, b) => a.id - b.id)[0]
        : state.accounts.find(
            (entry) =>
              entry.id === step.accountId && entry.status === "signed_in",
          );
    if (account !== undefined) return { account, step, index };
  }
  return null;
}

/**
 * The first signed-in account that answers `choice` and the step it
 * answers with, in the engine's order (a step without an account tries
 * every one of its provider, oldest first), or null when none is signed
 * in. This is the chat's default: its saved model, effort, and Fast mode,
 * and the account whose models the chat offers without a pick of its own.
 */
export function chatBase(
  state: AiState,
  choice: BotAi,
): { account: Account; step: AiStep } | null {
  const base = baseOf(state, choice);
  return base === null ? null : { account: base.account, step: base.step };
}

/**
 * How long a pick waits for its account's models, in ms: past the engine's
 * own limit for asking the CLI, and before the engine gives up on hearing
 * whether the page did what it was asked (15 s), so none is made after that.
 */
const PICK_LIMIT_MS = 12_000;

/** What a chat is asked to use; what is absent follows the saved choice. */
interface Wanted {
  /** Empty for Auto. */
  readonly model?: string | undefined;
  /** Runs `model`; absent for the account that answers by default. */
  readonly accountId?: number | undefined;
  /** Empty for Auto. */
  readonly effort?: string | undefined;
  readonly fast?: boolean | undefined;
}

/**
 * The pick that gives a chat of the bot `botId` what is `wanted`, or null
 * when that is the saved choice. Rejects with an `Error`, in words for the
 * user, without a signed-in account to run it, or when that account's CLI
 * does not list what is wanted.
 */
export async function pickFor(
  engineKey: string,
  state: AiState | null,
  botId: number,
  { model, accountId, effort, fast }: Wanted,
): Promise<ChatPick | null> {
  const choice = state?.bots.find((entry) => entry.botId === botId);
  const base =
    state === null || choice === undefined ? null : chatBase(state, choice);
  if (state === null || base === null) {
    throw new Error("No signed-in account answers that bot.");
  }
  const account =
    accountId === undefined
      ? base.account
      : state.accounts.find(
          (entry) => entry.id === accountId && entry.status === "signed_in",
        );
  if (account === undefined) {
    throw new Error("That AI account is not signed in.");
  }
  const named = model !== undefined && model !== "";
  const leveled = effort !== undefined && effort !== "";
  if (named || leveled || fast === true) {
    const models = await getModels(engineKey, account.id, {
      limitMs: PICK_LIMIT_MS,
    }).catch((): readonly ModelOption[] => []);
    if (models.length === 0) {
      throw new Error("The models of that AI account are unavailable now.");
    }
    if (named && !models.some((option) => option.id === model)) {
      throw new Error("That AI account does not offer this model.");
    }
    const used = model ?? base.step.model;
    if (leveled && !effortOptions(models, used).includes(effort)) {
      throw new Error("That model does not offer this effort.");
    }
    if (fast === true && !supportsFast(models, used)) {
      throw new Error("That model has no Fast mode.");
    }
  }
  return compose(
    {
      provider: account.provider,
      accountId: account.id,
      baseAccountId: base.account.id,
      savedModel: base.step.model,
    },
    model,
    effort,
    fast,
  );
}

/** What a pick resolves to with its account's models. */
interface Resolved {
  /** The model used. */
  readonly model: string;
  /** The chat's own effort, while the model may take it. */
  readonly effort: string | undefined;
  /** The effort without a chat choice; empty for Auto. */
  readonly savedEffort: string;
  /** The chat's own Fast mode, while the model has one. */
  readonly fast: boolean | undefined;
  /** The Fast mode without a chat choice. */
  readonly savedFast: boolean;
}

/**
 * `pick` (or none) against the default `step` and the models of the
 * pick's account (null while loading, empty when unavailable):
 *
 * - an effort the model used does not list is dropped, unless the account
 *   reports nothing about that model (yet);
 * - without its own effort, the base account's saved model keeps the saved
 *   effort; another model of that account keeps it only while listed with
 *   it; another account's model starts at Auto;
 * - Fast mode is only kept for a model listed with it, and without a chat
 *   choice it is on only for the saved model of the base account.
 */
function resolve(
  pick: ChatPick | undefined,
  step: AiStep,
  models: readonly ModelOption[] | null,
): Resolved {
  const model = pick?.model ?? step.model;
  const listed = models?.find((option) =>
    model === "" ? option.default : option.id === model,
  );
  const offered = effortOptions(models, model);
  // The base account answers: the saved choice is of this account.
  const home =
    pick?.model === undefined || pick.accountId === pick.baseAccountId;
  // The saved model runs, so the saved effort and Fast mode fit it.
  const saved = home && model === step.model;
  const savedEffort = step.effort ?? "";
  let effort = pick?.effort;
  if (
    listed !== undefined &&
    effort !== undefined &&
    effort !== "" &&
    !offered.includes(effort)
  ) {
    effort = undefined;
  }
  const fastModel = supportsFast(models, model);
  return {
    model,
    effort,
    savedEffort:
      saved || (home && offered.includes(savedEffort)) ? savedEffort : "",
    fast: fastModel ? pick?.fast : undefined,
    savedFast: saved && fastModel && step.fast === true,
  };
}

/**
 * What `pick` asks for with the models of its account (null while loading,
 * empty when unavailable), recomputed on every render so a catalog that
 * comes back later is applied again and nothing is lost (see `resolve`).
 * A pick with a model spells its effort and Fast mode out, so its account
 * runs exactly what the chat shows. Null when nothing is left to change.
 */
export function chatChoice(
  pick: ChatPick,
  step: AiStep,
  models: readonly ModelOption[] | null,
): ChatPick | null {
  const resolved = resolve(pick, step, models);
  const pinned = pick.model !== undefined;
  const effort = pinned
    ? (resolved.effort ?? resolved.savedEffort)
    : resolved.effort;
  const fast = pinned ? (resolved.fast ?? resolved.savedFast) : resolved.fast;
  return effort === pick.effort && fast === pick.fast
    ? pick
    : compose(pick, pick.model, effort, fast);
}

/**
 * What a message of a chat with `choice` (from `chatChoice`) asks the
 * engine for. A picked model names its account, which alone may answer:
 * Auto effort and Fast mode off are left out. Without one it keeps the
 * saved model and changes only effort or Fast mode.
 */
export function chatOverride(choice: ChatPick): ModelOverride {
  if (choice.model !== undefined) {
    return {
      provider: choice.provider,
      model: choice.model,
      accountId: choice.accountId,
      ...(choice.effort === undefined || choice.effort === ""
        ? {}
        : { effort: choice.effort }),
      ...(choice.fast === true ? { fast: true } : {}),
    };
  }
  return {
    provider: choice.provider,
    model: "",
    useSavedModel: true,
    ...(choice.effort === undefined ? {} : { effort: choice.effort }),
    ...(choice.fast === undefined ? {} : { fast: choice.fast }),
  };
}

/**
 * The chat picks of this page, one per direct chat of the engine and, for the
 * new chat not sent yet, one per bot it was to; a group has none. A pick holds
 * across sends, reconnects, and switching chats, and ends for good once
 * another account answers the bot by default, once its pinned account is
 * removed, or, without a model of its own, once the saved model changes.
 * Switching back never revives it, so no other account's or model's choice
 * is ever sent. A pinned account that signs out keeps the pick: its
 * messages fail rather than go to another account.
 *
 * The engine applies effort or Fast mode alone to the bot's first step
 * only, so while a later step answers, such a pick names that step's
 * account and model instead.
 */
export function useChatModels(
  engineKey: string,
  state: AiState | null,
): ChatModels {
  const [picks, setPicks] = useState<readonly Held[]>([]);
  const bases = new Map<
    number,
    { accountId: number; savedModel: string; first: boolean }
  >();
  if (state !== null) {
    for (const choice of state.bots) {
      const base = baseOf(state, choice);
      if (base !== null) {
        bases.set(choice.botId, {
          accountId: base.account.id,
          savedModel: base.step.model,
          first: base.index === 0,
        });
      }
    }
  }
  const matches = (held: Held) => {
    const base = bases.get(held.botId);
    const { pick } = held;
    if (base?.accountId !== pick.baseAccountId) return false;
    // Effort and Fast picked for the saved model are not the next one's,
    // nor that model's again: Fast is never turned back on unasked.
    if (pick.model === undefined) {
      return (
        pick.accountId === base.accountId && pick.savedModel === base.savedModel
      );
    }
    return (
      state?.accounts.some(
        (account) =>
          account.id === pick.accountId && account.provider === pick.provider,
      ) ?? false
    );
  };
  if (state !== null) {
    const kept = picks.filter(
      (held) => held.engineKey !== engineKey || matches(held),
    );
    if (kept.length !== picks.length) {
      setPicks(kept);
    }
  }
  // The new chat's session stands for whichever bot it is to.
  const mine = (held: Held, bot: Bot) =>
    held.engineKey === engineKey &&
    held.sessionId === bot.sessionId &&
    held.botId === bot.id;
  return {
    get(bot) {
      const held = picks.find((entry) => mine(entry, bot));
      return held !== undefined && matches(held) ? held.pick : undefined;
    },
    set(bot, pick) {
      const later =
        pick !== null &&
        pick.model === undefined &&
        bases.get(bot.id)?.first === false;
      const held =
        pick === null
          ? null
          : later
            ? { ...pick, model: pick.savedModel }
            : pick;
      setPicks((current) => [
        ...current.filter((entry) => !mine(entry, bot)),
        ...(held === null
          ? []
          : [
              {
                engineKey,
                sessionId: bot.sessionId,
                botId: bot.id,
                pick: held,
              },
            ]),
      ]);
    },
  };
}

/**
 * The compact choices of the chat header's pill, which are under the message
 * field on mobile: one button for the account and model ("Default" follows
 * the saved choice; picking a model, Auto
 * too, pins its account for this chat), the effort, and Fast mode while
 * the account lists Fast for the model. Choosing another account starts
 * from its own model's defaults: no effort or Fast mode carries over. A
 * choice other than the saved one applies to this chat only, is never
 * saved, and a status announces it without adding a line that would move
 * the message field.
 *
 * On mobile the row reserves room for Fast and a second line of text even
 * before either is needed.
 */
export function ChatModelPicker({
  engineKey,
  accounts,
  step,
  account,
  models,
  pick,
  onChange,
  onStart,
  disabled,
  visible,
}: {
  readonly engineKey: string;
  readonly accounts: readonly Account[];
  /** The step `account` answers with: the saved choice. */
  readonly step: AiStep;
  /** The signed-in account that answers by default (`chatBase`). */
  readonly account: Account;
  /** The models of the pick's account, else of `account`: null while loading, empty when unavailable. */
  readonly models: readonly ModelOption[] | null;
  readonly pick: ChatPick | undefined;
  readonly onChange: (pick: ChatPick | null) => void;
  readonly onStart: (provider: AccountProvider, accountId?: number) => void;
  readonly disabled: boolean;
  /** Whether the shortcut to choose a model may open the list. */
  readonly visible: boolean;
}) {
  const pinned = pick?.model !== undefined;
  const active =
    (pick?.model === undefined
      ? undefined
      : accounts.find((entry) => entry.id === pick.accountId)) ?? account;
  const resolved = resolve(pick, step, models);
  const shown = pick === undefined ? null : chatChoice(pick, step, models);
  const base: Base = pick ?? {
    provider: account.provider,
    accountId: account.id,
    baseAccountId: account.id,
    savedModel: step.model,
  };
  const change = (next: {
    effort?: string | undefined;
    fast?: boolean | undefined;
  }) => {
    onChange(
      compose(
        base,
        pick?.model,
        "effort" in next ? next.effort : pick?.effort,
        "fast" in next ? next.fast : pick?.fast,
      ),
    );
  };
  return (
    <div
      className="
        flex max-w-full min-w-0 items-center gap-1
        max-lg:min-h-12 max-lg:flex-1
        lg:gap-0
      "
    >
      <ChatAccountPicker
        engineKey={engineKey}
        accounts={accounts}
        account={active}
        model={resolved.model}
        models={models}
        savedAccount={account}
        savedModel={step.model}
        active={pinned}
        onPick={(target, model) => {
          // The chat's own effort stays within its account; Fast mode only
          // with the same model. Another account starts from its defaults.
          const same = target.id === active.id;
          const kept = same && model === resolved.model;
          if (!pinned || !kept) selectionFeedback();
          onChange({
            provider: target.provider,
            accountId: target.id,
            baseAccountId: account.id,
            savedModel: step.model,
            model,
            ...(same && pick?.effort !== undefined
              ? { effort: pick.effort }
              : {}),
            ...(kept && pick?.fast !== undefined ? { fast: pick.fast } : {}),
          });
        }}
        onReset={() => {
          if (shown !== null) selectionFeedback();
          onChange(null);
        }}
        onStart={onStart}
        disabled={disabled}
        visible={visible}
      />
      <EffortPicker
        label="Effort for this chat"
        models={models}
        model={resolved.model}
        value={resolved.effort}
        saved={resolved.savedEffort}
        chat
        onChange={(effort) => {
          if (effort !== resolved.effort) selectionFeedback();
          change({ effort });
        }}
      />
      {supportsFast(models, resolved.model) ? (
        <FastToggle
          label="Fast mode for this chat"
          pressed={resolved.fast ?? resolved.savedFast}
          onChange={(next) => {
            selectionFeedback();
            // Back to what the model has without a choice follows it again.
            change({ fast: next === resolved.savedFast ? undefined : next });
          }}
        />
      ) : null}
      {/* Announced, never shown: text appearing here would push the
          line apart. The changed controls' own look marks it instead. */}
      <span role="status" className="sr-only">
        {shown === null ? "" : CHAT_ONLY}
      </span>
    </div>
  );
}
