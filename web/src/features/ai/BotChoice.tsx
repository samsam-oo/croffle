import {
  useEffect,
  useMemo,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import type { AiSettings } from "./aiSettings";
import type * as api from "./api";
import { Approvals, useApprovals } from "./Approvals";
import { orderProblem, shown, type SaveState } from "./botAutosave";
import { BotOrder } from "./BotOrder";

const EMPTY_PAGE = {
  title: "Bot settings",
  description:
    "The models that answer each bot and the actions it may take without asking.",
} as const;

const DETAIL_DESCRIPTION =
  "The models that answer this bot and the actions it may take without asking.";

/**
 * How an order is used, under the list: what a chat's own model choice
 * changes, and, once there are fallbacks, when they answer. The unbound
 * step asks for its account.
 */
function orderNote(steps: readonly api.AiStep[]): string {
  const primary =
    "Chat overrides change only the primary model, effort, and Fast mode.";
  if (steps[0]?.provider === null) {
    return "Choose an account to connect this bot.";
  }
  return steps.length === 1
    ? primary
    : `Fallbacks run only before a reply starts. ${primary}`;
}

const STATUS: Readonly<Record<SaveState["kind"], string>> = {
  idle: "",
  saving: "Saving…",
  saved: "Saved.",
  replaced: "Changed on another device.",
  failed: "",
};

/**
 * One bot's settings: the models that answer it (its model order, each step
 * an account and the model it asks for, tried top to bottom) and its
 * approvals. Settings lists the bots in its menu and names the one shown
 * here (the first bot when it names none or one since removed); every bot
 * keeps this one view, so a write outlives switching bots. Every valid
 * change is saved at once (see botAutosave.ts); there is no Save button.
 * `children` (the bot's connected accounts) follow the approvals.
 */
export function BotChoice({
  settings,
  bots,
  state,
  failed,
  approvalsRevision,
  botId,
  children,
}: {
  /** Loads and saves the choices and approvals; outlives this page. */
  readonly settings: AiSettings;
  readonly bots: readonly Bot[];
  /** The AI settings; null until they first load. */
  readonly state: api.AiState | null;
  /** The newest load failed; a loaded `state` is the last loaded one. */
  readonly failed: boolean;
  /** Cursor of the newest approval policy change seen; a change reloads. */
  readonly approvalsRevision: bigint;
  /** The bot shown; the first bot when undefined or not among `bots`. */
  readonly botId?: number | undefined;
  /** Sections shown after the approvals. */
  readonly children?: ReactNode;
}) {
  const { saver } = settings;
  const { edits, draft } = useSyncExternalStore(
    saver.subscribe,
    saver.getSnapshot,
  );
  const approvals = useApprovals(settings.approvals, approvalsRevision, bots);
  const labels = useMemo(() => botLabels(bots), [bots]);

  const bot = bots.find((entry) => entry.id === botId) ?? bots[0];
  const detailId = bot?.id ?? null;

  // Leaving the page (another page, or Settings closing) keeps a typed model.
  useEffect(
    () => () => {
      saver.commitModel("leave");
    },
    [saver],
  );
  // Leaving a bot for another keeps its typed model.
  useEffect(
    () => () => {
      saver.commitModel("blur");
    },
    [saver, detailId],
  );

  const known = new Map(
    (state?.accounts ?? []).map((account) => [account.id, account]),
  );
  const saving = [...edits.values()].some((entry) => entry.sending !== null);
  const failures = [...edits].flatMap(([id, entry]) =>
    entry.state.kind === "failed"
      ? [
          {
            botId: id,
            message: entry.state.message,
            name: labels.get(id) ?? "Unknown bot",
          },
        ]
      : [],
  );
  const loadProblem = (
    <SettingsRow
      label={<span role="alert">AI settings are not available right now.</span>}
      control={
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            void settings.load();
          }}
        >
          Retry
        </Button>
      }
    />
  );
  const notices =
    (failed && state !== null) || failures.length > 0 ? (
      <SettingsSection>
        <SettingsGroup>
          {failed && state !== null ? (
            <SettingsRow
              label={
                <span role="alert">
                  Could not refresh the AI settings. Showing the last loaded
                  ones.
                </span>
              }
              control={null}
            />
          ) : null}
          {failures.map((failure) => (
            <SettingsRow
              key={failure.botId}
              label={<span role="alert">{failure.message}</span>}
              description={
                failure.botId === detailId ? undefined : failure.name
              }
              control={
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label={
                    failure.botId === detailId
                      ? "Retry"
                      : `Retry ${failure.name}`
                  }
                  onClick={() => {
                    saver.retry(failure.botId);
                  }}
                >
                  Retry
                </Button>
              }
            />
          ))}
        </SettingsGroup>
      </SettingsSection>
    ) : null;

  if (bot === undefined) {
    return (
      <SettingsPage
        title={EMPTY_PAGE.title}
        description={EMPTY_PAGE.description}
        action={
          <span role="status" className="text-sm text-muted-foreground">
            {saving ? STATUS.saving : ""}
          </span>
        }
      >
        {notices}
        <SettingsSection>
          <SettingsGroup>
            <SettingsRow label="No bots yet." control={null} />
          </SettingsGroup>
        </SettingsSection>
      </SettingsPage>
    );
  }
  const stored = state?.bots.find((entry) => entry.botId === bot.id);
  const edit = edits.get(bot.id);
  const value = stored === undefined ? null : shown(stored, edit, known);
  const problem = value === null ? null : orderProblem(value.steps, known);
  let order: ReactNode;
  if (state === null) {
    order = (
      <SettingsGroup>
        {failed ? loadProblem : <SettingsRow label="Loading…" control={null} />}
      </SettingsGroup>
    );
  } else if (value === null) {
    order = (
      <SettingsGroup>
        <SettingsRow
          label="This bot's AI choice is not available yet."
          control={null}
        />
      </SettingsGroup>
    );
  } else {
    // A step being added belongs to the bot it was started for.
    order = (
      <BotOrder
        key={bot.id}
        settings={settings}
        state={state}
        choice={value}
        draft={draft}
      />
    );
  }
  return (
    <SettingsPage
      title={labels.get(bot.id) ?? bot.name}
      description={DETAIL_DESCRIPTION}
      action={
        <span role="status" className="text-sm text-muted-foreground">
          {saving ? STATUS.saving : STATUS[edit?.state.kind ?? "idle"]}
        </span>
      }
    >
      {notices}
      <SettingsSection
        id="order"
        title="Model order"
        busy={state === null && !failed}
        description={
          value === null ? undefined : problem === null ? (
            orderNote(value.steps)
          ) : (
            <span role="alert">{problem}</span>
          )
        }
      >
        {order}
      </SettingsSection>
      {/* Each bot's approvals open folded. */}
      <Approvals
        key={`approvals:${String(bot.id)}`}
        settings={approvals}
        botId={bot.id}
      />
      {children}
    </SettingsPage>
  );
}
