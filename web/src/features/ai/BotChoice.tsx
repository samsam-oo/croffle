import {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import {
  Button,
  SettingsJumpContext,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import {
  BOT_TABS,
  botPanelHref,
  type BotTab,
  botTabOf,
  MODEL_ORDER_ID,
} from "../settings/botPanels";
import { ChannelPanel, ChannelTabs, tabId } from "../settings/ChannelTabs";
import { ProfileContext } from "../shell/navigation";
import type { AiSettings } from "./aiSettings";
import type * as api from "./api";
import { Approvals } from "./Approvals";
import { Asking } from "./Asking";
import { orderProblem, shown, type SaveState } from "./botAutosave";
import { BotOrder } from "./BotOrder";
import { Learning } from "./Learning";
import { Permissions } from "./Permissions";
import type { Policy, PolicySnapshot } from "./policyAutosave";
import { usePolicies } from "./usePolicies";

const EMPTY_PAGE = {
  title: "Bot settings",
  description: "Models, approvals, channels, and apps for each bot.",
} as const;

const DETAIL_DESCRIPTION =
  "Models, approvals, channels, and apps for this bot.";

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

/** Whether the bot's newest change to a policy was not saved. */
function unsaved(snapshot: PolicySnapshot<Policy>, botId: number): boolean {
  return snapshot.edits.get(botId)?.state.kind === "failed";
}

/**
 * The tab of the bot's page shown, and those shown so far, which stay
 * mounted. In Settings the address alone decides the tab, so that a search
 * result, a link, and Back show the part they name; outside of it the page
 * keeps the tab itself. Another bot starts over.
 */
function useBotTab(botId: number | null): {
  readonly tab: BotTab;
  readonly opened: ReadonlySet<BotTab>;
  readonly choose: (tab: BotTab) => void;
} {
  const jumps = useContext(SettingsJumpContext);
  const fresh = () => ({
    botId,
    chosen: "general" as BotTab,
    opened: new Set<BotTab>(),
  });
  const [state, setState] = useState(fresh);
  let next = state.botId === botId ? state : fresh();
  const tab = jumps === null ? next.chosen : botTabOf(jumps.target?.id);
  if (!next.opened.has(tab)) {
    next = { ...next, opened: new Set([...next.opened, tab]) };
  }
  if (next !== state) {
    setState(next);
  }
  return {
    tab,
    opened: next.opened,
    choose: (chosen) => {
      if (chosen === tab) {
        return;
      }
      if (jumps === null) {
        setState((current) => ({ ...current, chosen }));
      } else {
        jumps.name(BOT_TABS.find(({ id }) => id === chosen)?.item ?? null);
      }
    },
  };
}

function ProfileEntry({ botId }: { readonly botId: number }) {
  const profiles = useContext(ProfileContext);
  if (profiles === null) {
    return null;
  }
  return (
    <SettingsSection>
      <SettingsGroup>
        <SettingsRow
          label="Profile"
          description="Photo, personality, memories, and skills."
          control={
            <Button
              size="sm"
              variant="secondary"
              aria-haspopup="dialog"
              disabled={!profiles.online}
              onClick={() => {
                profiles.show(botId);
              }}
            >
              Open profile
            </Button>
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

/** The Model order section of a bot's settings; see BotOrder.tsx. */
function ModelOrder({
  settings,
  state,
  failed,
  botId,
}: {
  readonly settings: AiSettings;
  /** The AI settings; null until they first load. */
  readonly state: api.AiState | null;
  /** The newest load failed. */
  readonly failed: boolean;
  readonly botId: number;
}) {
  const { saver } = settings;
  const { edits, draft } = useSyncExternalStore(
    saver.subscribe,
    saver.getSnapshot,
  );
  const known = new Map(
    (state?.accounts ?? []).map((account) => [account.id, account]),
  );
  const stored = state?.bots.find((entry) => entry.botId === botId);
  const value =
    stored === undefined ? null : shown(stored, edits.get(botId), known);
  const problem = value === null ? null : orderProblem(value.steps, known);
  return (
    <SettingsSection
      id={MODEL_ORDER_ID}
      href={botPanelHref(botId, MODEL_ORDER_ID)}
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
      {state !== null && value !== null ? (
        // A step being added belongs to the bot it was started for.
        <BotOrder
          key={botId}
          settings={settings}
          state={state}
          choice={value}
          draft={draft}
        />
      ) : (
        <SettingsGroup>
          {state !== null ? (
            <SettingsRow
              label="This bot's AI choice is not available yet."
              control={null}
            />
          ) : failed ? (
            <SettingsRow
              label={
                <span role="alert">
                  AI settings are not available right now.
                </span>
              }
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
          ) : (
            <SettingsRow label="Loading…" control={null} />
          )}
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}

/**
 * One bot's settings in four tabs. General: the models that answer it (its
 * model order, each step an account and the model it asks for, tried top to
 * bottom), how often it asks the user questions, and what it learns by
 * itself. Access: its approvals and permissions. Channels:
 * `channelPermissions`. Apps: `children`, its connected accounts and apps.
 * A tab mounts, and so loads, what only it needs when it is first shown.
 *
 * Settings lists the bots in its menu and names the one shown here (the first
 * bot when it names none or one since removed); every bot keeps this one
 * view, so a write outlives switching bots. Every valid change is saved at
 * once (see botAutosave.ts and policyAutosave.ts); there is no Save button.
 * A tab not shown is marked while a change in it was not saved.
 */
export function BotChoice({
  settings,
  bots,
  state,
  failed,
  approvalsRevision,
  permissionsRevision,
  askingRevision,
  learningRevision,
  botId,
  channelPermissions,
  channelsUnsaved,
  children,
}: {
  /** Loads and saves what the page shows; outlives it. */
  readonly settings: AiSettings;
  readonly bots: readonly Bot[];
  /** The AI settings; null until they first load. */
  readonly state: api.AiState | null;
  /** The newest load failed; a loaded `state` is the last loaded one. */
  readonly failed: boolean;
  /** Cursor of the newest approval policy change seen; a change reloads. */
  readonly approvalsRevision: bigint;
  /** Cursor of the newest permission change seen; a change reloads. */
  readonly permissionsRevision: bigint;
  /** Cursor of the newest asking mode change seen; a change reloads. */
  readonly askingRevision: bigint;
  /** Cursor of the newest learning change seen; a change reloads. */
  readonly learningRevision: bigint;
  /** The bot shown; the first bot when undefined or not among `bots`. */
  readonly botId?: number | undefined;
  /** The section with the bot's channel permissions. */
  readonly channelPermissions?: ReactNode;
  /** Whether a change to channel permissions was not saved. */
  readonly channelsUnsaved: boolean;
  /** The sections with the bot's connected accounts and apps. */
  readonly children?: ReactNode;
}) {
  const { saver } = settings;
  const { edits } = useSyncExternalStore(saver.subscribe, saver.getSnapshot);
  const approvals = usePolicies(settings.approvals, approvalsRevision, bots);
  const permissions = usePolicies(
    settings.permissions,
    permissionsRevision,
    bots,
  );
  const asking = usePolicies(settings.asking, askingRevision, bots);
  const learning = usePolicies(settings.learning, learningRevision, bots);
  const labels = useMemo(() => botLabels(bots), [bots]);

  const bot = bots.find((entry) => entry.id === botId) ?? bots[0];
  const detailId = bot?.id ?? null;
  const base = useId();
  const { tab, opened, choose } = useBotTab(detailId);

  // A tab chosen while the page is scrolled starts at its top, right below
  // the tabs, which stay in view.
  useLayoutEffect(() => {
    const bar = document.getElementById(tabId(base, tab));
    const panel = document.getElementById(`${base}-panel-${tab}`);
    if (
      bar !== null &&
      panel !== null &&
      panel.getBoundingClientRect().top < bar.getBoundingClientRect().bottom
    ) {
      panel.scrollIntoView({ block: "start" });
    }
  }, [base, tab]);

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
  /** By tab. A failed model order shows above every tab already. */
  const problems: Readonly<Record<BotTab, boolean>> = {
    general:
      unsaved(asking.snapshot, bot.id) || unsaved(learning.snapshot, bot.id),
    access:
      unsaved(approvals.snapshot, bot.id) ||
      unsaved(permissions.snapshot, bot.id),
    channels: channelsUnsaved,
    apps: false,
  };
  const tabs = BOT_TABS.map(({ id, label }) => ({
    id,
    label,
    // The tab shown says it itself.
    unsaved: id !== tab && problems[id],
  }));
  const elsewhere = tabs.filter((entry) => entry.unsaved);
  let status = "";
  if (saving) {
    status = STATUS.saving;
  } else if (elsewhere.length > 0) {
    status = `Not saved: ${elsewhere.map(({ label }) => label).join(", ")}.`;
  } else if (tab === "general") {
    status = STATUS[edits.get(bot.id)?.state.kind ?? "idle"];
  }
  return (
    <SettingsPage
      title={labels.get(bot.id) ?? bot.name}
      description={DETAIL_DESCRIPTION}
      action={
        <span role="status" className="text-sm text-muted-foreground">
          {status}
        </span>
      }
      tabs={
        <ChannelTabs
          base={base}
          label="Bot settings"
          tabs={tabs}
          active={tab}
          onChange={choose}
        />
      }
    >
      {notices}
      <ChannelPanel base={base} id="general" active={tab === "general"}>
        {opened.has("general") ? (
          <>
            <ProfileEntry botId={bot.id} />
            <ModelOrder
              settings={settings}
              state={state}
              failed={failed}
              botId={bot.id}
            />
            <Asking
              key={`asking:${String(bot.id)}`}
              settings={asking}
              engineKey={settings.engineKey}
              botId={bot.id}
            />
            <Learning
              key={`learning:${String(bot.id)}`}
              settings={learning}
              engineKey={settings.engineKey}
              botId={bot.id}
              skillsApproval={
                approvals.snapshot.stored?.get(bot.id)?.skills ?? null
              }
            />
          </>
        ) : null}
      </ChannelPanel>
      <ChannelPanel base={base} id="access" active={tab === "access"}>
        {opened.has("access") ? (
          <>
            <Approvals settings={approvals} botId={bot.id} />
            <Permissions settings={permissions} botId={bot.id} />
          </>
        ) : null}
      </ChannelPanel>
      <ChannelPanel base={base} id="channels" active={tab === "channels"}>
        {opened.has("channels") ? channelPermissions : null}
      </ChannelPanel>
      <ChannelPanel base={base} id="apps" active={tab === "apps"}>
        {opened.has("apps") ? children : null}
      </ChannelPanel>
    </SettingsPage>
  );
}
