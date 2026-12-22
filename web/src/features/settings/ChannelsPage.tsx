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
} from "./ChannelDetail";
import { AddChannel } from "./ChannelForms";
import { ChannelIcon } from "./ChannelIcon";
import * as api from "./channels";
import { ChannelStore } from "./channelStore";
import { Announcer } from "./McpPage";
import { Problem } from "./Problem";

/** How often the state of running connections is read again. */
export const POLL_MS = 3000;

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
      <ChannelIcon provider={config.provider} />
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
 * is added in a dialog and then opened, since it starts open to no one.
 * Reloads when any device changes a channel (`revision`), and reads the state
 * of running ones every `POLL_MS`.
 */
export function ChannelsPage({
  engineKey,
  bots,
  revision,
  botId,
}: {
  readonly engineKey: string;
  /** The engine's live bot roster. */
  readonly bots: readonly Bot[];
  /** Cursor of the newest channel change seen; a change reloads. */
  readonly revision: bigint;
  /** The bot the chat shows, chosen first for a new channel. */
  readonly botId: number | undefined;
}) {
  const hintId = useId();
  const addButton = useRef<HTMLButtonElement>(null);
  const store = useMemo(() => new ChannelStore(engineKey), [engineKey]);
  const { channels, loadFailed, drafts, replaced } = useSyncExternalStore(
    store.subscribe,
    store.getSnapshot,
  );
  const [openId, setOpenId] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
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

  if (shown !== undefined) {
    const { id } = shown;
    return (
      <ChannelDetail
        key={id}
        connection={shown}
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
        onBack={() => {
          setNote(null);
          setOpenId(null);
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
            setAdding(next);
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
              bots={bots}
              labels={labels}
              botId={botId}
              connections={connections}
              onBusy={setHeld}
              onAdd={async (config, secrets) => {
                const added = await store.add(config, secrets);
                setAdding(false);
                setOpenId(added);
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
            <div className="flex flex-col items-center gap-3 p-6 text-center">
              <span className="flex gap-2">
                <ChannelIcon provider="discord" />
                <ChannelIcon provider="slack" />
                <ChannelIcon provider="incoming" />
                <ChannelIcon provider="outgoing" />
              </span>
              <span className="flex flex-col gap-1">
                <span className="text-base font-medium text-foreground">
                  No channels yet.
                </span>
                <span className="text-sm text-muted-foreground">
                  Add a Discord or Slack bot, or a webhook. Rooms linked by the
                  engine’s environment variables are not listed here.
                </span>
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
                        setOpenId(connection.id);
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
