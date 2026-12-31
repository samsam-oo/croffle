import { Eye, Search, Users } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { useT, type t as Translate } from "../../i18n";
import {
  Button,
  Input,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  Switch,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type {
  Bot,
  ChatEvent,
  ChatTree,
  Engine,
  MessageHit,
  TreeChange,
} from "../connection";
import { useJobCounts } from "../jobs/useJobs";
import { botLabels } from "../labels";
import { chatTitle, isUnusedPrimary } from "../roster/explorer";
import {
  moreLabel,
  searchNote,
  useMessageSearch,
} from "../roster/messageSearch";
import { searchKey } from "../roster/TreeDialogModel";
import { messagePage, navigate } from "../shell/navigation";
import { hiddenByDefault } from "./api";
import { Problem } from "./Problem";
import { chatDetail, PutAwayChats, type PutAwayItem } from "./PutAwayChats";

/** The DOM ids Settings search jumps to. */
export const HIDDEN_ID = "hidden-chats";
export const HIDDEN_BY_DEFAULT_ID = "hidden-by-default";

const NO_EVENTS: readonly ChatEvent[] = [];

/** The hidden chats, most recent first, also those in an archived folder. */
function hiddenIn(
  tree: ChatTree,
  bots: readonly Bot[],
  jobs: ReadonlyMap<bigint, number>,
  t: typeof Translate,
): readonly PutAwayItem[] {
  const folders = new Map(tree.folders.map((folder) => [folder.id, folder]));
  const names = botLabels(bots);
  return tree.chats
    .filter((chat) => chat.hidden === true && !isUnusedPrimary(chat, bots))
    .sort((a, b) => b.activity - a.activity || b.id - a.id)
    .map((chat) => {
      const detail = chatDetail(t, chat, names, folders);
      const running = jobs.get(BigInt(chat.id));
      return {
        key: String(chat.id),
        title: chatTitle(chat, names),
        lead:
          chat.room === undefined ? (
            <BotAvatar name={names.get(chat.botId) ?? ""} botId={chat.botId} />
          ) : (
            <Users
              aria-hidden="true"
              className="size-5 shrink-0 text-muted-foreground"
            />
          ),
        // No row of the chat list tells what runs here.
        detail:
          running === undefined
            ? detail
            : `${t("jobs.running", { count: running })} · ${detail}`,
        change: { op: "hide", id: chat.id, hidden: false },
        open: () => {
          navigate("workspace", String(chat.id));
        },
      };
    });
}

/**
 * Whether new chats of apps and bots start hidden, for every device. Read
 * again whenever `revision`, the newest change seen, moves.
 */
function HiddenByDefault({
  engineKey,
  online,
  revision,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly revision: bigint;
}) {
  const t = useT();
  /** Null until loaded. */
  const [hide, setHide] = useState<boolean | null>(null);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState<{
    /** The choice that was not saved; undefined for one not loaded. */
    readonly choice: boolean | undefined;
  } | null>(null);
  const latest = useRef(0);

  const send = useCallback(
    (choice?: boolean) => {
      latest.current += 1;
      const ticket = latest.current;
      return hiddenByDefault(engineKey, choice).then(
        (stored) => {
          // A later request knows better.
          if (ticket !== latest.current) return;
          setHide(stored);
          setFailed(null);
        },
        () => {
          if (ticket === latest.current) setFailed({ choice });
        },
      );
    },
    [engineKey],
  );
  useEffect(() => {
    if (online) void send();
    return () => {
      latest.current += 1;
    };
  }, [online, revision, send]);

  const choose = (choice?: boolean) => {
    setSaving(true);
    setFailed(null);
    void send(choice).finally(() => {
      setSaving(false);
    });
  };
  const label = t("settings.item.hiddenByDefault");
  return (
    <SettingsSection
      busy={hide === null && failed === null && online}
      id={HIDDEN_BY_DEFAULT_ID}
      description={
        online ? undefined : <span role="status">{t("settings.offline")}</span>
      }
    >
      <SettingsGroup>
        <SettingsRow
          label={label}
          description={t("settings.hidden.hint")}
          control={
            <Switch
              label={label}
              checked={hide === true}
              disabled={hide === null || saving || !online}
              onCheckedChange={choose}
            />
          }
        />
      </SettingsGroup>
      <Problem
        onRetry={
          failed === null || !online
            ? undefined
            : () => {
                choose(failed.choice);
              }
        }
      >
        {failed === null
          ? null
          : t(
              failed.choice === undefined
                ? "settings.hidden.loadFailed"
                : "settings.hidden.saveFailed",
            )}
      </Problem>
    </SettingsSection>
  );
}

/**
 * The chats that work without being in the chat list. Each opens as usual,
 * or goes back to the list from here.
 */
export function HiddenPage({
  engineKey,
  bots,
  events = NO_EVENTS,
  tree,
  changeTree,
  searchMessages,
  online,
}: {
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  readonly events?: readonly ChatEvent[] | undefined;
  /** The engine's chat tree; undefined until loaded. */
  readonly tree: ChatTree | undefined;
  readonly changeTree: ((change: TreeChange) => Promise<number>) | undefined;
  readonly searchMessages?: Engine["searchMessages"];
  /** Whether the engine is reachable, so a change can be sent. */
  readonly online: boolean;
}) {
  const t = useT();
  const jobs = useJobCounts();
  const [query, setQuery] = useState("");
  const messages = useMessageSearch(online ? searchMessages : undefined, query);
  const items = useMemo(
    () => (tree === undefined ? undefined : hiddenIn(tree, bots, jobs, t)),
    [tree, bots, jobs, t],
  );
  const words = searchKey(query).split(/\s+/u).filter(Boolean);
  const matches = new Map<number, MessageHit>();
  for (const hit of messages.hits) {
    if (!matches.has(hit.sessionId)) matches.set(hit.sessionId, hit);
  }
  const filtered = items?.flatMap((item) => {
    const key = searchKey(`${item.title} ${item.detail}`);
    const titleMatch = words.every((word) => key.includes(word));
    const hit = matches.get(Number(item.key));
    return titleMatch || hit !== undefined
      ? [
          {
            ...item,
            snippet: hit?.snippet,
            ...(hit === undefined
              ? {}
              : {
                  open: () => {
                    navigate(
                      "workspace",
                      messagePage(BigInt(hit.sessionId), hit.cursor),
                    );
                  },
                }),
          },
        ]
      : [];
  });
  const note =
    query.trim() === ""
      ? null
      : searchNote(
          messages,
          (filtered?.length ?? 0) > 0,
          filtered?.filter((item) => item.snippet !== undefined).length ?? 0,
        );
  const more = moreLabel(messages, filtered?.length ?? 0);
  const revision = useMemo(
    () =>
      events.findLast(
        ({ kind, text }) =>
          kind === "settings_changed" && text === "chats.hidden",
      )?.cursor ?? 0n,
    [events],
  );

  return (
    <SettingsPage
      title={t("settings.page.hidden")}
      description={t("bots.hidden.description")}
    >
      <HiddenByDefault
        engineKey={engineKey}
        online={online}
        revision={revision}
      />
      <PutAwayChats
        id={HIDDEN_ID}
        title={t("bots.hidden.count", { count: items?.length ?? 0 })}
        items={filtered}
        description={t("bots.hidden.explanation")}
        tools={
          <div className="flex flex-col gap-2">
            <div className="relative">
              <Search
                aria-hidden="true"
                className="
                  pointer-events-none absolute top-3 left-4 size-4
                  text-muted-foreground
                "
              />
              <Input
                type="search"
                aria-label={t("bots.hidden.search")}
                placeholder={t("bots.hidden.search")}
                value={query}
                onChange={(event) => {
                  setQuery(event.currentTarget.value);
                }}
                className="rounded-full pl-10"
              />
            </div>
            {note === null ? null : (
              <p role="status" className="px-1 text-sm text-muted-foreground">
                {note}
              </p>
            )}
            {more === null || messages.more === null ? null : (
              <Button
                size="sm"
                variant="ghost"
                disabled={messages.state === "searching"}
                onClick={messages.more}
                className="self-start"
              >
                {more}
              </Button>
            )}
          </div>
        }
        changeTree={changeTree}
        online={online}
        wording={{
          list: t("settings.hidden.list"),
          empty: t(
            query.trim() === ""
              ? "settings.hidden.empty"
              : "bots.hidden.noMatches",
          ),
          connect: t("settings.hidden.connect"),
          icon: Eye,
          menu: t("menu.showInList"),
          button: t("settings.hidden.show"),
          busy: t("settings.hidden.showing"),
          buttonOf: (title) => t("settings.hidden.showOf", { title }),
          done: (title) => t("settings.hidden.shown", { title }),
          failed: (title, problem) =>
            t("settings.hidden.failed", { title, problem }),
        }}
      />
    </SettingsPage>
  );
}
