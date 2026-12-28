import { ArrowLeft, ArrowRight, Clock } from "lucide-react";
import {
  useId,
  useMemo,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import { Button } from "../../ui";
import { useFloatingList } from "../ai/floatingList";
import type { ChatRoom } from "../connection";
import type { SharedThread } from "../people/threads";
import { parseRouteId, useWorkspaceHistory } from "../shell/navigation";
import { WorkspaceSearch, type SearchPlace } from "./WorkspaceSearch";

interface Labels {
  readonly chats: ReadonlyMap<number, ChatRoom>;
  readonly threads: readonly SharedThread[] | undefined;
  readonly names: ReadonlyMap<number, string>;
}

const SETTINGS: Readonly<Record<string, string>> = {
  general: "General",
  "ai-accounts": "AI Accounts",
  integrations: "Integrations",
  server: "Server",
  nodes: "Nodes",
  devices: "Devices",
  federation: "Federation",
  channels: "Channels",
  members: "Members",
  "archived-chats": "Archived chats",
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
    const title = SETTINGS[section];
    return typeof title === "string" ? `Settings · ${title}` : "Settings";
  }
  return chatPageLabel(chat, threads, chats);
}

/** History can resolve earlier conversations; the tab uses the visible one. */
export function chatPageLabel(
  chat: string | null,
  threads: Labels["threads"],
  chats?: Labels["chats"],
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
  const title = chats.get(id)?.title ?? "Chat";
  if (detail === "messages") return `${title} · Message`;
  if (detail === "screen") return `${title} · Screen`;
  if (detail === "browser") return `${title} · Browser`;
  return title;
}

/** Stay mounted with the workspace, including while the rail is hidden. */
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
    if (bar === undefined || bar === null) return items;
    for (const page of recent) {
      const chat =
        page.settings === null && page.profileId === null ? page.chat : null;
      // Don't offer a chat that disappeared or was archived after the visit.
      if (chat !== null) {
        const id = parseRouteId(chat.split("/", 1)[0] ?? null);
        if (id !== null && !chats.has(id)) continue;
      }
      items.push({
        key: chat === null ? `page:${page.key}` : `chat:${chat}`,
        kind: "page",
        title: pageLabel(page, { chats, threads, names }),
        unread: 0,
        draft: false,
        open: page.go,
      });
    }
    return items;
  }, [bar, recent, chats, threads, names]);
  const listId = useId();
  const [open, setOpen] = useState(false);
  const shown = open && bar !== undefined && recent.length > 0;
  if (open && !shown) setOpen(false);
  const { root, trigger, list, attributes, close, onKeyDown, onBlur } =
    useFloatingList<HTMLDivElement>(shown, setOpen, "below");

  if (bar === undefined) return children;
  if (bar === null) return null;
  return createPortal(
    <>
      <div className="flex shrink-0">
        <Button
          variant="ghost"
          size="icon"
          className="
            rounded-md
            in-titlebar:frame-control
          "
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
          className="
            rounded-md
            in-titlebar:frame-control
          "
          aria-label="Go forward"
          title="Go forward"
          disabled={forward === null}
          onClick={forward ?? undefined}
        >
          <ArrowRight aria-hidden="true" className="size-4" />
        </Button>
        <div ref={root} className="flex" onKeyDown={onKeyDown} onBlur={onBlur}>
          <Button
            ref={trigger}
            variant="ghost"
            size="icon"
            className="
              rounded-md
              in-titlebar:frame-control
            "
            aria-label="Recent pages"
            title="Recent pages"
            disabled={recent.length === 0}
            aria-expanded={shown}
            aria-controls={shown ? listId : undefined}
            onMouseDown={(event) => {
              // WebKit otherwise blurs the open list before the toggle click.
              if (shown) event.preventDefault();
            }}
            onClick={(event) => {
              if (shown) close();
              else {
                event.currentTarget.focus();
                setOpen(true);
              }
            }}
          >
            <Clock aria-hidden="true" className="size-4" />
          </Button>
          {shown ? (
            <div
              ref={list}
              id={listId}
              role="group"
              aria-label="Recent pages"
              {...attributes}
              tabIndex={-1}
              className="
                step-popover z-overlay flex w-1/3 flex-col gap-0.5
                overflow-y-auto overscroll-contain rounded-xl bg-surface-raised
                p-1 text-foreground shadow-md
                focus-visible:outline-none
              "
            >
              {recent.map((page) => {
                const title = pageLabel(page, { chats, threads, names });
                return (
                  <Button
                    key={page.key}
                    variant="ghost"
                    size="sm"
                    title={title}
                    className="
                      w-full min-w-0 justify-start px-2 text-sm font-normal
                    "
                    onClick={() => {
                      close();
                      page.go();
                    }}
                  >
                    <span className="truncate">{title}</span>
                  </Button>
                );
              })}
            </div>
          ) : null}
        </div>
      </div>
      <WorkspaceSearch {...search} recent={places} />
    </>,
    bar,
  );
}
