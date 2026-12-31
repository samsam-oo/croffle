import { ArrowLeft, ArrowRight } from "lucide-react";
import { useMemo, type ComponentProps, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { t, useT, type PlainKey } from "../../i18n";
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
  say: typeof t,
): string {
  if (profileId !== null) {
    const name = names.get(profileId);
    return name === undefined
      ? say("roster.page.profile")
      : say("roster.page.profileOf", { name });
  }
  if (settings !== null) {
    const [section = "", bot = null] = settings.split("/", 2);
    if (section === "bot-settings") {
      const id = parseRouteId(bot);
      const name = id === null ? undefined : names.get(id);
      return `${say("settings.title")} · ${name ?? say("roster.page.bots")}`;
    }
    const title = Object.hasOwn(SETTINGS, section)
      ? SETTINGS[section]
      : undefined;
    return title === undefined
      ? say("settings.title")
      : `${say("settings.title")} · ${say(title)}`;
  }
  return chatPageLabel(chat, threads, chats, names, say);
}

const NO_NAMES: Labels["names"] = new Map();

/** History can resolve earlier conversations; the tab uses the visible one. */
export function chatPageLabel(
  chat: string | null,
  threads: Labels["threads"],
  chats?: Labels["chats"],
  names: Labels["names"] = NO_NAMES,
  say = t,
): string {
  switch (chat) {
    case null:
    case "list":
      return say("roster.chats");
    case "new-bot":
      return say("roster.newBot");
    case "inbox":
      return say("roster.page.inbox");
    case "people":
      return say("roster.page.friends");
    case "people/join":
      return say("roster.page.joinRoom");
  }
  const [parent = "", detail] = chat.split(/[/?]/u, 2);
  if (parent === "new") return say("roster.newChat");
  if (parent === "shared")
    return (
      threads?.find((thread) => thread.id === detail)?.title ??
      say("roster.page.chat")
    );
  const id = parseRouteId(parent);
  if (id === null || chats === undefined) return say("roster.chats");
  const room = chats.get(id);
  const title =
    room === undefined ? say("roster.page.chat") : chatTitle(room, names, say);
  if (detail === "messages") return say("roster.page.message", { chat: title });
  if (detail === "screen") return say("roster.page.screen", { chat: title });
  if (detail === "browser") return say("roster.page.browser", { chat: title });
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
  const say = useT();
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
        title: pageLabel(page, { chats, threads, names }, say),
        unread: 0,
        draft: false,
        open: page.go,
      });
    }
    return items;
  }, [bar, recent, chats, threads, names, say]);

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
                className="in-window-strip:short-control in-window-strip:w-6"
                aria-label={t("roster.page.back")}
                title={t("roster.page.back")}
                disabled={back === null}
                onClick={back ?? undefined}
              >
                <ArrowLeft aria-hidden="true" className="size-4" />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                className="in-window-strip:short-control in-window-strip:w-6"
                aria-label={t("roster.page.forward")}
                title={t("roster.page.forward")}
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
