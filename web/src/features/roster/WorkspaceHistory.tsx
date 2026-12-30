import { ArrowLeft, ArrowRight } from "lucide-react";
import { useMemo, type ComponentProps, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { useT, type PlainKey, type t as Translate } from "../../i18n";
import { Button } from "../../ui";
import type { ChatRoom } from "../connection";
import type { SharedThread } from "../people/threads";
import { parseRouteId, useWorkspaceHistory } from "../shell/navigation";
import { chatTitle } from "./explorer";
import { WorkspaceSearch, type SearchPlace } from "./WorkspaceSearch";

interface Labels {
  readonly chats: ReadonlyMap<number, ChatRoom>;
  readonly threads: readonly SharedThread[] | undefined;
  readonly names: ReadonlyMap<number, string>;
}

const SETTINGS: Readonly<Record<string, PlainKey>> = {
  general: "settings.page.general",
  shortcuts: "settings.page.shortcuts",
  "ai-accounts": "settings.page.aiAccounts",
  integrations: "settings.page.integrations",
  server: "settings.page.server",
  nodes: "settings.page.nodes",
  devices: "settings.page.devices",
  federation: "settings.page.federation",
  channels: "settings.page.channels",
  members: "settings.page.members",
  "archived-chats": "settings.page.archived",
  "hidden-chats": "settings.page.hidden",
};

/** Resolve names from the current workspace. Never display paths or previews. */
function pageLabel(
  {
    chat,
    settings,
    profileId,
  }: {
    readonly chat: string | null;
    readonly settings: string | null;
    readonly profileId: number | null;
  },
  { chats, threads, names }: Labels,
  t: typeof Translate,
): string {
  if (profileId !== null) {
    const name = names.get(profileId);
    return name === undefined ? "Bot profile" : `Profile · ${name}`;
  }
  if (settings !== null) {
    const [section = "", bot = null] = settings.split("/", 2);
    if (section === "bot-settings") {
      const id = parseRouteId(bot);
      const name = id === null ? undefined : names.get(id);
      return `Settings · ${name ?? "Bots"}`;
    }
    const title = Object.hasOwn(SETTINGS, section)
      ? SETTINGS[section]
      : undefined;
    return title === undefined
      ? t("settings.title")
      : `${t("settings.title")} · ${t(title)}`;
  }
  return chatPageLabel(chat, threads, chats, names);
}

const NO_NAMES: Labels["names"] = new Map();

/** History can resolve earlier conversations; the tab uses the visible one. */
export function chatPageLabel(
  chat: string | null,
  threads: Labels["threads"],
  chats?: Labels["chats"],
  names: Labels["names"] = NO_NAMES,
): string {
  switch (chat) {
    case null:
    case "list":
      return "Chats";
    case "new-bot":
      return "New bot";
    case "inbox":
      return "Inbox";
    case "people":
      return "Friends";
    case "people/join":
      return "Join room";
  }
  const [parent = "", detail] = chat.split(/[/?]/u, 2);
  if (parent === "new") return "New chat";
  if (parent === "shared")
    return threads?.find((thread) => thread.id === detail)?.title ?? "Chat";
  const id = parseRouteId(parent);
  if (id === null || chats === undefined) return "Chats";
  const room = chats.get(id);
  const title = room === undefined ? "Chat" : chatTitle(room, names);
  if (detail === "messages") return `${title} · Message`;
  if (detail === "screen") return `${title} · Screen`;
  if (detail === "browser") return `${title} · Browser`;
  return title;
}

/**
 * The search of the wide rail, which also offers the pages visited lately,
 * and the arrows back and forward, in the `bar` the workspace has for them.
 * Without a bar it shows `children` instead. Stay mounted with the
 * workspace, including while the rail is hidden.
 */
export function WorkspaceHistory({
  admin,
  bar,
  children,
  chats,
  threads,
  names,
  ...search
}: Labels &
  Omit<ComponentProps<typeof WorkspaceSearch>, "recent"> & {
    readonly admin: boolean;
    readonly bar: HTMLDivElement | null | undefined;
    readonly children: ReactNode;
  }) {
  const t = useT();
  const { back, forward, recent: visits } = useWorkspaceHistory();
  // Direct bot reviews use a shared route but have no chat to revisit.
  const recent = useMemo(
    () =>
      visits.filter(({ chat, settings, profileId }) =>
        settings !== null
          ? admin || !/^(?:members|federation)(?:\/|$)/u.test(settings)
          : profileId !== null ||
            !chat?.startsWith("shared/") ||
            threads?.some((thread) => `shared/${thread.id}` === chat),
      ),
    [visits, threads, admin],
  );
  const places = useMemo(() => {
    const items: SearchPlace[] = [];
    if (bar === undefined) return items;
    for (const page of recent) {
      const chat =
        page.settings === null && page.profileId === null ? page.chat : null;
      // Don't offer a chat that left the chat list after the visit.
      if (chat !== null) {
        const id = parseRouteId(chat.split("/", 1)[0] ?? null);
        if (id !== null && !chats.has(id)) continue;
      }
      items.push({
        key: chat === null ? `page:${page.key}` : `chat:${chat}`,
        kind: "page",
        title: pageLabel(page, { chats, threads, names }, t),
        unread: 0,
        draft: false,
        open: page.go,
      });
    }
    return items;
  }, [bar, recent, chats, threads, names, t]);

  if (bar === undefined) return children;
  return (
    <>
      {bar === null
        ? null
        : createPortal(
            <>
              <Button
                variant="ghost"
                size="icon"
                className="in-window-strip:short-control"
                aria-label="Go back"
                title="Go back"
                disabled={back === null}
                onClick={back ?? undefined}
              >
                <ArrowLeft aria-hidden="true" className="size-4" />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                className="in-window-strip:short-control"
                aria-label="Go forward"
                title="Go forward"
                disabled={forward === null}
                onClick={forward ?? undefined}
              >
                <ArrowRight aria-hidden="true" className="size-4" />
              </Button>
            </>,
            bar,
          )}
      <WorkspaceSearch {...search} recent={places} />
    </>
  );
}
