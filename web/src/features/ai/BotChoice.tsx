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

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  SettingsJumpContext,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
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
import { ImageGeneration } from "./ImageGeneration";
import { Learning } from "./Learning";
import { Permissions } from "./Permissions";
import type { Policy, PolicySnapshot } from "./policyAutosave";
import { usePolicies } from "./usePolicies";

const STATUS: Readonly<Record<SaveState["kind"], PlainKey | null>> = {
  idle: null,
  saving: "ai.policy.saving",
  saved: "ai.policy.saved",
  replaced: "ai.policy.replaced",
  failed: null,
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
          label={t("ai.bot.profile")}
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
              {t("ai.bot.profile.open")}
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
      title={t("ai.order")}
      busy={state === null && !failed}
      description={
        problem !== null ? (
          <span role="alert">{problem}</span>
        ) : value?.steps[0]?.provider === null ? (
          t("ai.order.unbound")
        ) : undefined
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
            <SettingsRow label={t("ai.order.missing")} control={null} />
          ) : failed ? (
            <SettingsRow
              label={<span role="alert">{t("ai.unavailable")}</span>}
              control={
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    void settings.load();
                  }}
                >
                  {t("ai.policy.retry")}
                </Button>
              }
            />
          ) : (
            <SettingsRow label={t("common.loading")} control={null} />
          )}
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}

/**
 * One bot's settings in four tabs. General: the models that answer it (its
 * model order, each step an account and the model it asks for, tried top to
 * bottom), the accounts that make its pictures, how often it asks the user
 * questions, what it learns by itself, and deleting the bot. Access: its
 * approvals and permissions. Channels:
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
  imagesRevision,
  botId,
  deletion,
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
  /** Cursor of the newest image account change seen; a change reloads. */
  readonly imagesRevision: bigint;
  /** The bot shown; the first bot when undefined or not among `bots`. */
  readonly botId?: number | undefined;
  /** The section for deleting this bot, only while its page is open. */
  readonly deletion?: ReactNode;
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
  const images = usePolicies(settings.images, imagesRevision, bots);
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
            name: labels.get(id) ?? t("ai.bot.unknown"),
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
              label={<span role="alert">{t("ai.stale")}</span>}
              control={null}
            />
          ) : null}
          {failures.map((failure) => (
            <SettingsRow
              key={failure.botId}
              label={<span role="alert">{t(failure.message)}</span>}
              description={
                failure.botId === detailId ? undefined : failure.name
              }
              control={
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label={
                    failure.botId === detailId
                      ? t("ai.policy.retry")
                      : t("ai.bot.retry", { bot: failure.name })
                  }
                  onClick={() => {
                    saver.retry(failure.botId);
                  }}
                >
                  {t("ai.policy.retry")}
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
        title={t("ai.bot.settings")}
        action={
          <span role="status" className="text-sm text-muted-foreground">
            {saving ? t("ai.policy.saving") : ""}
          </span>
        }
      >
        {notices}
        <SettingsSection>
          <SettingsGroup>
            <SettingsRow label={t("ai.bot.none")} control={null} />
          </SettingsGroup>
        </SettingsSection>
      </SettingsPage>
    );
  }
  /** By tab. A failed model order shows above every tab already. */
  const problems: Readonly<Record<BotTab, boolean>> = {
    general:
      unsaved(images.snapshot, bot.id) ||
      unsaved(asking.snapshot, bot.id) ||
      unsaved(learning.snapshot, bot.id),
    access:
      unsaved(approvals.snapshot, bot.id) ||
      unsaved(permissions.snapshot, bot.id),
    channels: channelsUnsaved,
    apps: false,
  };
  const tabs = BOT_TABS.map(({ id, title }) => ({
    id,
    label: t(title),
    // The tab shown says it itself.
    unsaved: id !== tab && problems[id],
  }));
  const elsewhere = tabs.filter((entry) => entry.unsaved);
  let status = "";
  if (saving) {
    status = t("ai.policy.saving");
  } else if (elsewhere.length > 0) {
    status = t("ai.bot.unsaved", {
      tabs: elsewhere.map(({ label }) => label).join(", "),
    });
  } else if (tab === "general") {
    const key = STATUS[edits.get(bot.id)?.state.kind ?? "idle"];
    status = key === null ? "" : t(key);
  }
  return (
    <SettingsPage
      title={labels.get(bot.id) ?? bot.name}
      description={t("bots.settings.description")}
      scope={
        <div className="flex min-w-0 items-center gap-4 py-1">
          <BotAvatar
            name={labels.get(bot.id) ?? bot.name}
            botId={bot.id}
            size="xl"
          />
          <div className="flex min-w-0 flex-col gap-1">
            <span className="text-sm font-semibold wrap-break-word">
              {labels.get(bot.id) ?? bot.name}
            </span>
            <span className="text-sm text-muted-foreground">
              {t("bots.settings.workspace")}
            </span>
          </div>
        </div>
      }
      action={
        <span role="status" className="text-sm text-muted-foreground">
          {status}
        </span>
      }
      tabs={
        <ChannelTabs
          base={base}
          label={t("ai.bot.settings")}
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
            <ModelOrder
              settings={settings}
              state={state}
              failed={failed}
              botId={bot.id}
            />
            <ImageGeneration
              key={`images:${String(bot.id)}`}
              settings={images}
              accounts={state?.accounts ?? null}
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
            />
            <ProfileEntry botId={bot.id} />
            {tab === "general" ? deletion : null}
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
