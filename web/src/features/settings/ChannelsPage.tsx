import { ChevronRight, Plus } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import {
  Badge,
  Button,
  Dialog,
  DialogTrigger,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import {
  CHANNELS_ID,
  ChannelDetail,
  statusText,
  summaryText,
  tabOf,
} from "./ChannelDetail";
import { AddChannel, KINDS } from "./ChannelForms";
import * as api from "./channels";
import { ChannelStore } from "./channelStore";
import { useSettingsDetail } from "./detailRoute";
import { Announcer } from "./McpPage";
import { Problem } from "./Problem";

/** How often the state of running connections is read again. */
export const POLL_MS = 3000;

/** What the address names in place of a channel while one is added. */
const NEW = "new";

/** Why credentials cannot be entered here, or null when they can. */
function unavailable(channels: api.Channels): string | null {
  return channels.enabled
    ? null
    : "The engine cannot keep credentials now. Ask its operator to check its encryption key.";
}

/** One channel of the list; the whole row opens it. */
function ChannelRow({
  connection,
  config,
  owner,
  onOpen,
}: {
  readonly connection: api.Connection;
  /** Its config as shown: the stored one, or the one being saved. */
  readonly config: api.ChannelConfig;
  readonly owner: string;
  readonly onOpen: () => void;
}) {
  const detailId = useId();
  const status = statusText(connection, config);
  return (
    <Button
      variant="ghost"
      data-channel={connection.id}
      aria-label={`Open ${config.name}, ${api.PROVIDERS[config.provider]}`}
      aria-describedby={detailId}
      onClick={onOpen}
      className="
        w-full justify-start gap-3 rounded-xl bg-surface-raised p-3 text-left
        whitespace-normal
      "
    >
      {/* The state sits under the summary, or at the right on a wide screen. */}
      <span
        className="
          flex min-w-0 flex-1 flex-col items-start gap-1
          sm:flex-row sm:items-center sm:gap-3
        "
      >
        <span
          className="
            flex max-w-full min-w-0 flex-col
            sm:flex-1
          "
        >
          <span className="truncate text-base text-foreground">
            {config.name}
          </span>
          <span
            id={detailId}
            className="
              text-sm font-normal wrap-break-word text-muted-foreground
            "
          >
            {summaryText(config, owner)}
            <span className="sr-only">. {status.label}</span>
          </span>
        </span>
        <Badge variant={status.variant} dot aria-hidden="true">
          {status.label}
        </Badge>
      </span>
      <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
    </Button>
  );
}

/**
 * Settings → Channels: the Discord and Slack bots and the webhooks connected
 * to croffle, as a list, or one of them with everything about it. A channel
 * is added in a dialog and then opened, on the step it still needs if any.
 * The address names the channel and its tab, or the kind being added.
 * Reloads when any device changes a channel (`revision`), and reads the state
 * of running ones every `POLL_MS`.
 */
export function ChannelsPage({
  engineKey,
  store: shared,
  bots,
  revision,
  botId,
}: {
  readonly engineKey: string;
  /** The channels of `engineKey`, shared with other pages; else its own. */
  readonly store?: ChannelStore | undefined;
  /** The engine's live bot roster. */
  readonly bots: readonly Bot[];
  /** Cursor of the newest channel change seen; a change reloads. */
  readonly revision: bigint;
  /** The bot the chat shows, chosen first for a new channel. */
  readonly botId: number | undefined;
}) {
  const hintId = useId();
  const addButton = useRef<HTMLButtonElement>(null);
  const store = useMemo(
    () => shared ?? new ChannelStore(engineKey),
    [shared, engineKey],
  );
  const { channels, loadFailed, drafts, replaced } = useSyncExternalStore(
    store.subscribe,
    store.getSnapshot,
  );
  /** What the store held before this page loaded it, which may be old. */
  const [before] = useState(channels);
  const { id: openId, view, show } = useSettingsDetail("channels");
  /** The engine is asking the platform: the dialog stays. */
  const [held, setHeld] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const labels = useMemo(() => botLabels(bots), [bots]);

  useEffect(() => {
    store.load();
  }, [store, revision]);

  const connections = channels?.connections ?? [];
  const running = connections.some(({ config }) => config.enabled);
  useEffect(() => {
    if (!running) return undefined;
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") store.load();
    }, POLL_MS);
    return () => {
      clearInterval(timer);
    };
  }, [running, store]);

  const shown = connections.find(({ id }) => id === openId);
  const shownId = shown?.id ?? null;
  const tab =
    shown === undefined
      ? null
      : tabOf(drafts.get(shown.id)?.config ?? shown.config, view);
  const kind = KINDS.find((entry) => entry === view) ?? "discord";

  // The address of a channel that is gone, or without a tab or kind that
  // exists, is corrected before anything else can change it. Only what was
  // loaded since the page was shown tells that a channel is gone.
  const gone =
    openId !== null &&
    openId !== NEW &&
    shown === undefined &&
    channels !== null &&
    channels !== before &&
    !loadFailed;
  const named = openId === NEW ? kind : tab;
  useLayoutEffect(() => {
    if (gone) show(null, null, "replace");
    else if (named !== null && named !== view) show(openId, named, "replace");
  }, [gone, named, openId, show, view]);

  // Back in the list, the focus returns to the channel that was open.
  const lastShown = useRef<string | null>(null);
  useLayoutEffect(() => {
    const previous = lastShown.current;
    lastShown.current = shownId;
    if (previous === null || shownId !== null) return;
    (
      document.querySelector<HTMLElement>(`[data-channel="${previous}"]`) ??
      addButton.current
    )?.focus();
  }, [shownId]);

  const blocked = channels === null ? null : unavailable(channels);

  if (shown !== undefined && tab !== null) {
    const { id } = shown;
    return (
      <ChannelDetail
        key={id}
        connection={shown}
        tab={tab}
        connections={connections}
        draft={drafts.get(id)}
        replaced={replaced.has(id)}
        secretsBlocked={blocked}
        bots={bots}
        labels={labels}
        onEdit={(config) => {
          store.edit(id, config);
        }}
        onRetry={() => {
          store.retry(id);
        }}
        onUndo={() => {
          store.undo(id);
        }}
        onReplace={(secrets) => store.replaceSecrets(id, secrets)}
        onRemove={async () => {
          await store.remove(id);
          setNote(`Removed ${shown.config.name}.`);
        }}
        onTest={(message) => store.test(id, message)}
        onTab={(next) => {
          show(id, next);
        }}
        onBack={() => {
          setNote(null);
          show(null);
        }}
      />
    );
  }

  const full = connections.length >= api.MAX_CONNECTIONS;
  let hint: string | null = blocked;
  if (full) {
    hint = `All ${String(api.MAX_CONNECTIONS)} channels are in use. Remove one to add another.`;
  } else if (channels !== null && bots.length === 0) {
    hint = "Create a bot first: a channel always belongs to one.";
  }
  // The new channel may take the last place before its request is answered.
  const adding = openId === NEW && channels !== null && (held || hint === null);

  return (
    <SettingsPage
      title="Channels"
      description="Let people talk to your bots on Discord and Slack, and connect other services with webhooks."
      action={
        <Dialog
          open={adding}
          onOpenChange={(next) => {
            if (held) return;
            setNote(null);
            if (next) show(NEW, kind);
            else show(null);
          }}
        >
          <DialogTrigger asChild>
            <Button
              ref={addButton}
              size="sm"
              disabled={channels === null || hint !== null}
              aria-describedby={hint === null ? undefined : hintId}
            >
              <Plus aria-hidden="true" className="size-4" />
              Add channel
            </Button>
          </DialogTrigger>
          {adding ? (
            <AddChannel
              provider={kind}
              onProvider={(next) => {
                show(NEW, next);
              }}
              bots={bots}
              labels={labels}
              botId={botId}
              connections={connections}
              onBusy={setHeld}
              onAdd={(config, secrets) => store.add(config, secrets)}
              onAdded={(added) => {
                // Back leads to the list, not to a form already sent.
                show(added, null, "replace");
              }}
            />
          ) : null}
        </Dialog>
      }
    >
      <Announcer note={note} />
      <SettingsSection
        id={CHANNELS_ID}
        busy={channels === null && !loadFailed}
        description={
          hint === null ? undefined : <span id={hintId}>{hint}</span>
        }
      >
        <SettingsGroup layout={connections.length === 0 ? undefined : "list"}>
          {channels === null ? (
            <p className="px-3 py-2 text-sm text-muted-foreground">
              {loadFailed
                ? "Could not load the channels."
                : "Loading the channels…"}
            </p>
          ) : connections.length === 0 ? (
            <div className="flex flex-col items-center gap-1 p-6 text-center">
              <span className="text-base font-medium text-foreground">
                No channels yet.
              </span>
              <span className="text-sm text-muted-foreground">
                Add a Discord or Slack bot, or a webhook. Rooms linked by the
                engine’s environment variables are not listed here.
              </span>
            </div>
          ) : (
            <ul aria-label="Channels" className="flex flex-col gap-2">
              {connections.map((connection) => {
                const config =
                  drafts.get(connection.id)?.config ?? connection.config;
                return (
                  <li key={connection.id}>
                    <ChannelRow
                      connection={connection}
                      config={config}
                      owner={labels.get(config.owner) ?? "A removed bot"}
                      onOpen={() => {
                        setNote(null);
                        show(connection.id, tabOf(config, null));
                      }}
                    />
                  </li>
                );
              })}
            </ul>
          )}
        </SettingsGroup>
        {loadFailed ? (
          <Problem
            onRetry={() => {
              store.load();
            }}
          >
            {channels === null
              ? "Check the connection to the engine."
              : "Could not refresh the channels. Showing the last loaded ones."}
          </Problem>
        ) : null}
      </SettingsSection>
    </SettingsPage>
  );
}
