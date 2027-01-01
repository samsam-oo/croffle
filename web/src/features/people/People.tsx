import { LockKeyhole, UserRound, Users } from "lucide-react";
import {
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { t, type PlainKey } from "../../i18n";
import { ChatHistories } from "../chat/histories";
import { Button, cn, Tooltip } from "../../ui";
import type { Bot, ChatRoom, ChatTree, Engine } from "../connection";
import { getFederation } from "../connection/federation";
import { invalid } from "../connection/http";
import type { Item } from "../inbox/api";
import { ChatNotifications } from "../inbox/preferences";
import { ArchivedBar } from "../chat/ArchivedBar";
import { type StoredChat, useRestoring } from "../chat/restoring";
import { archiveIndex } from "../roster/explorer";
import { MobileNavigation, NavigationButton } from "../shell/MobileNavigation";
import {
  currentRoute,
  navigate,
  parseRouteId,
  useMessageCursor,
  useRouteParam,
} from "../shell/navigation";
import { validDomain } from "./address";
import {
  accounts,
  changeAccount,
  changeContacts,
  contacts,
  directoryProblem,
  load,
  loadHeads,
  post,
  problem,
  roster,
} from "./api";
import { Contacts, type Destination } from "./Contacts";
import { RoomDrafts } from "./drafts";
import { Inbox, pendingForBot } from "./Inbox";
import { LiveRooms, TYPING_PACE_MS } from "./live";
import { Room } from "./Room";
import { roomParticipants } from "./roomMentions";
import { useThreads, type SharedThread } from "./threads";
import {
  isDirectReview,
  memberLabel,
  type Action,
  type Local,
  type People,
  type PeopleApi,
  type Submit,
} from "./types";
import { usePoll } from "./usePoll";
import type { RoomStream } from "./useRoomLog";

const HOME = "people";
const ROOM_CHANGES = [RpcMethod.PEOPLE_GET];
const ACCOUNT_CHANGES = [RpcMethod.ACCOUNTS_GET];
const FEDERATION_CHANGES = [RpcMethod.FEDERATION_GET];
const SOCIAL_CHANGES = [RpcMethod.SOCIAL_GET];

async function readDomain(key: string) {
  const { enabled, domain } = await getFederation(key);
  if (enabled && !validDomain(domain)) throw invalid();
  return { data: enabled ? domain : "", etag: null };
}

function show(page: string) {
  navigate("chat", page);
}

function isMembers(settings: string | null) {
  return settings === "members" || settings === "members/items/members";
}

export function openThread(id: string) {
  show(`shared/${id}`);
}

/** A shared link or suggestion can arrive independently of the roster. */
export function roomInArchive(tree: ChatTree | undefined, id: string): boolean {
  if (tree === undefined) return false;
  const chat = tree.chats.find(({ room }) => room === id);
  if (chat !== undefined) return archiveIndex(tree.folders).archivedChat(chat);
  const folder = tree.rooms?.find((room) => room.roomId === id)?.folderId;
  return (
    folder !== undefined && archiveIndex(tree.folders).hiddenFolder(folder)
  );
}

/** Where a room is. Of one not among the chats only the folder is archived. */
function placeOf(
  tree: ChatTree | undefined,
  chat: ChatRoom | undefined,
  room: string,
): StoredChat {
  if (chat !== undefined) {
    const { id, archived, folderId } = chat;
    return { id, archived, folderId };
  }
  const folderId = tree?.rooms?.find(({ roomId }) => roomId === room)?.folderId;
  return { id: 0, archived: false, folderId: folderId ?? null };
}

/** An archived chat has nothing to decide. */
const NO_REQUESTS: People["pending"] = [];

interface PeopleView {
  /** The open room is archived, or a folder it is in: it is read only. */
  archived: boolean;
  active: boolean;
  room: string | null;
  local: Local | null;
  destination: Pick<Item, "kind" | "target"> | null;
  route: string | null;
  threads: SharedThread[];
  busy: boolean;
  posting: boolean;
  run: (action: Action) => Promise<void>;
  submit: Submit;
  api: PeopleApi | null;
  domain: string | null | undefined;
  data: People | null;
  entry: ReactNode;
  contactPage: Destination;
  showContact: (page: Destination) => void;
  notice: ReactNode;
  membersNotice: ReactNode;
  review: (id: string) => void;
  drafts: RoomDrafts;
  setReview: (open: boolean) => void;
  inbox: boolean;
  /** The open room in the chat tree, where its posts are in the log. */
  chat: ChatRoom | undefined;
  stream: RoomStream | undefined;
  /** Goes again to the message the address names in the open room. */
  revisit: () => void;
  /** Names a room for everyone in it; the caller tells of a failure. */
  rename: (room: string, title: string) => Promise<void>;
}

/** The workspace, and thus all account data, is keyed by the pairing. No
 * shared message or private request enters a bot's event log or composer. */
export function usePeople(
  engine: Engine,
  route: string | null,
  destination: PeopleView["destination"],
  exposed: boolean,
): PeopleView {
  const { key, tree } = engine;
  const online = engine.status === "online";
  // A link to one of its messages names a room by its chat, as any other.
  const routeId = parseRouteId(route);
  const opened =
    /^shared\/([a-f0-9]{32})$/.exec(route ?? "")?.[1] ??
    (routeId === null
      ? undefined
      : tree?.chats.find(({ id }) => id === routeId)?.room) ??
    null;
  const settings = useRouteParam("settings");
  const members = isMembers(settings);
  const home = route === HOME;
  // Contact details have their own Back button, not the root navigation.
  const linked =
    home && destination?.kind === "friend" ? destination.target : null;
  const [fromInbox, setFromInbox] = useState<string | null>(null);
  const [contactPage, showContact] = useState<Destination>("home");
  if (linked !== fromInbox || (!home && contactPage !== "home")) {
    setFromInbox(linked);
    showContact(linked === null ? "home" : { contact: linked });
  }
  const directory = home || members;
  const administration =
    settings === "federation" || settings === "federation/items/federation";
  // Behind the list on a phone keep the draft, but stop marking messages read.
  const request = destination?.kind === "request" ? destination.target : null;
  const [selected, setSelected] = useState({ room: opened, request });
  const active = home || opened !== null;
  const rooms = usePoll(
    key,
    online,
    active,
    engine.chatRooms === true ? loadHeads : load,
    ROOM_CHANGES,
  );
  const candidate = route === "list" ? selected.room : opened;
  const current = useMemo(
    () =>
      candidate === null
        ? null
        : (rooms.data?.rooms.find((local) => local.room.id === candidate) ??
          null),
    [rooms.data, candidate],
  );
  // Only visible live conversations keep a draft behind the list. Closed
  // history still opens when the tree snapshot trails the room status.
  const history =
    current !== null &&
    (isDirectReview(current) || current.room.status === "closed");
  const stored = useMemo(
    () => !history && candidate !== null && roomInArchive(tree, candidate),
    [candidate, tree, history],
  );
  const chat = useMemo(
    () =>
      candidate === null
        ? undefined
        : tree?.chats.find((entry) => entry.room === candidate),
    [candidate, tree],
  );
  const restoring = useRestoring(
    key,
    candidate === null ? undefined : (chat?.id ?? 0),
  );
  const archived = !history && (stored || restoring?.state === "busy");
  // One that is put away while it is open is left, as any other chat is.
  const listed = chat !== undefined && !archived && chat.hidden !== true;
  const [shown, setShown] = useState({ room: candidate, listed });
  if (shown.room !== candidate || (listed && !shown.listed))
    setShown({ room: candidate, listed });
  const putAway =
    opened !== null &&
    chat !== undefined &&
    !listed &&
    shown.room === candidate &&
    shown.listed;
  useLayoutEffect(() => {
    if (putAway) navigate("chat", "list", "replace");
  }, [putAway]);
  const dismiss = route === "list" && (history || archived);
  // An archived one is read like one that ended, until it is back.
  const local = useMemo(
    () =>
      dismiss || current === null
        ? null
        : archived && current.room.status === "active"
          ? { ...current, room: { ...current.room, status: "closed" as const } }
          : current,
    [dismiss, current, archived],
  );
  const room = dismiss ? null : candidate;
  const [inbox, setInbox] = useState<string | null>(
    request === null ? null : room,
  );
  // Back and Forward can point at a request in the room already on screen.
  if (selected.room !== room || selected.request !== request) {
    setSelected({ room, request });
    if (request !== null) setInbox(room);
    else if (room !== inbox || selected.request !== null) setInbox(null);
  }
  const users = usePoll(
    key,
    online,
    directory || administration,
    accounts,
    ACCOUNT_CHANGES,
  );
  // Read it again on the way back from where an admin can change it.
  const federation = usePoll(
    key,
    online && home && !administration,
    contactPage === "profile",
    readDomain,
    FEDERATION_CHANGES,
  );
  const social = usePoll(key, online, directory, contacts, SOCIAL_CHANGES);
  const threads = useThreads(
    rooms.data,
    social.data,
    exposed ? opened : null,
    engine,
  );
  const [drafts] = useState(() => new RoomDrafts());
  const [live] = useState(() => new LiveRooms());
  const [histories] = useState(() => new ChatHistories());
  const { roomSignals } = engine;
  useEffect(() => roomSignals?.subscribe(live.hear), [roomSignals, live]);
  const cursor = useMessageCursor(BigInt(chat?.id ?? 0));
  const [visits, setVisits] = useState(0);
  const typed = useRef({ room: "", at: 0 });
  const onTyping = useCallback(() => {
    if (room === null) return;
    const now = Date.now();
    if (typed.current.room === room && now - typed.current.at < TYPING_PACE_MS)
      return;
    typed.current = { room, at: now };
    // Nobody waits for it: the next one tells the same.
    post(key, { op: "typing", room }).catch(() => undefined);
  }, [key, room]);
  const onFetch = useCallback(() => {
    // The next time it is asked for says how it went.
    if (room !== null) post(key, { op: "fetch", room }).catch(() => undefined);
  }, [key, room]);
  // The log tells of it, so nothing is read again and nothing else waits.
  const onReact = useCallback(
    (target: string, emoji: string, on: boolean) =>
      room === null
        ? Promise.reject(new Error("Disconnected"))
        : post(key, { op: "react", room, post: target, emoji, on }),
    [key, room],
  );
  const onLatest = useCallback(() => {
    if (room !== null && cursor !== null)
      navigate("chat", `shared/${room}`, "replace");
  }, [room, cursor]);
  const stream = useMemo<RoomStream | undefined>(
    () =>
      local?.log === undefined
        ? undefined
        : {
            engine,
            histories,
            live,
            cursor,
            visits,
            onTyping,
            onFetch,
            onReact,
            onLatest,
          },
    [
      local,
      engine,
      histories,
      live,
      cursor,
      visits,
      onTyping,
      onFetch,
      onReact,
      onLatest,
    ],
  );
  const [pendingWrite, setPendingWrite] = useState<{
    sendingTo: string | null;
  } | null>(null);
  const working = pendingWrite !== null;
  const [error, setError] = useState<PlainKey | null>(null);
  const target = members ? "settings/members" : route;
  const [page, setPage] = useState(target);
  if (page !== target) {
    setPage(target);
    setError(null);
  }
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const isMounted = () => mounted.current;
  const busy = working || !online;
  const refresh = async () => {
    setError(null);
    await Promise.all([rooms.refresh(), users.refresh(), social.refresh()]);
  };
  // A late reply must not take over a page or pairing opened in the meantime.
  const change = async <T,>(
    write: () => Promise<T>,
    explain: (reason: unknown) => PlainKey,
    done?: (result: T) => void,
    reportError: (problem: PlainKey) => void = setError,
    sendingTo: string | null = null,
  ): Promise<T> => {
    if (!isMounted() || !online) throw new Error("Disconnected");
    // Compare full addresses. The pane's route is just "new" even when
    // the address names recipients, and those may change during the write.
    const source = currentRoute().chat;
    const stillHere = () => {
      const current = currentRoute();
      return (
        isMounted() &&
        (members
          ? isMembers(current.settings)
          : current.settings === null && current.chat === source)
      );
    };
    setError(null);
    setPendingWrite({ sendingTo });
    try {
      const result = await write();
      if (stillHere()) done?.(result);
      return result;
    } catch (reason) {
      if (stillHere()) reportError(explain(reason));
      throw reason;
    } finally {
      setPendingWrite(null);
    }
  };
  const run = (action: Action) => {
    // Details and the conversation share an address but not a history entry.
    const entry: unknown = window.history.state;
    return change(
      async () => {
        await post(key, action);
        // Leaving refreshes the list immediately.
        if (action.op === "close" && window.history.state === entry) return;
        await rooms.refresh();
      },
      (reason) => problem(reason, action),
      () => {
        if (action.op === "close" && window.history.state === entry) {
          // The wide layout resolves the list from its selection synchronously.
          flushSync(() => {
            setSelected({ room: null, request: null });
            navigate("workspace", "list", "replace");
          });
        }
      },
      setError,
      action.op === "send" ? action.room : null,
    );
  };
  const rename = async (id: string, title: string) => {
    const action = { op: "rename", room: id, title } as const;
    await change(
      async () => {
        try {
          await post(key, action);
        } catch (reason) {
          // Refused, it may tell whose server is older.
          await rooms.refresh();
          throw reason;
        }
        // The form that asked for it does not wait for the list.
        void rooms.refresh();
      },
      (reason) => problem(reason, action),
      undefined,
      () => undefined,
    );
  };
  const submit: Submit = (action) => {
    // Errors are already announced by change.
    run(action).catch(() => undefined);
  };
  const api: PeopleApi | null =
    users.data === null || social.data === null
      ? null
      : {
          accounts: users.data,
          contacts: social.data,
          busy,
          account: (action) =>
            change(
              async () => {
                const reply = await changeAccount(key, action);
                if (action.op === "suspend") await refresh();
                else if (action.op === "update") {
                  // Its form closes at once.
                  void users.refresh();
                  void rooms.refresh();
                } else if (action.op === "role" || action.op === "transfer")
                  await users.refresh();
                return reply;
              },
              (reason) => directoryProblem(reason, action),
            ),
          roster: async (id) => {
            if (
              !isMounted() ||
              !online ||
              local?.room.id !== id ||
              local.me !== users.data?.me.id
            )
              throw invalid();
            const [seats, friends] = await Promise.all([
              roster(key, local),
              social.refresh(),
            ]);
            if (friends === undefined) throw invalid();
            return seats;
          },
          social: async (action, reportError) => {
            await change(
              async () => {
                const id = await changeContacts(key, action);
                if (
                  action.op === "request" ||
                  action.op === "grant" ||
                  action.op === "revoke" ||
                  action.op === "expand"
                ) {
                  // Asked for in a dialog, which closes at once.
                  void social.refresh();
                  void rooms.refresh();
                } else if (action.op === "chat") {
                  const snapshot = await rooms.refresh();
                  if (action.direct) {
                    // A room ID alone does not confirm the requested audience.
                    const local = snapshot?.rooms.find(
                      (item) => item.room.id === id,
                    );
                    const selected = action.members[0];
                    const owner = local?.room.members.find(
                      (member) => member.id === selected?.user,
                    );
                    const ids = selected?.bot_ids;
                    if (
                      !local?.room.direct ||
                      local.room.status !== "active" ||
                      local.bot_id !== null ||
                      local.me !== users.data?.me.id ||
                      owner === undefined ||
                      (ids === undefined
                        ? owner.bot === null
                        : owner.bots?.length !== ids.length ||
                          !owner.bots.every((bot) => ids.includes(bot.id)))
                    )
                      throw invalid();
                  }
                } else if (action.op === "block" || action.op === "remove") {
                  await Promise.all([social.refresh(), rooms.refresh()]);
                } else await social.refresh();
                return id;
              },
              (reason) => directoryProblem(reason, action),
              (id) => {
                if (action.op === "chat" && id !== null) openThread(id);
              },
              reportError &&
                ((problem) => {
                  reportError(t(problem), problem);
                }),
            );
          },
        };
  const requests = useMemo(() => {
    const data = rooms.data;
    if (!data?.pending.length) return 0;
    let count = 0;
    for (const item of data.pending) {
      if (data.rooms.some((local) => pendingForBot(local, item))) count++;
    }
    return count;
  }, [rooms.data]);
  const pending =
    requests +
    (social.data?.filter(({ relation }) => relation === "incoming").length ??
      0);
  const failed = directory ? users.failed || social.failed : rooms.failed;
  const subject = members ? "members" : home ? "friends" : "chat";
  const message =
    error ??
    ((active || members) && !online
      ? (`people.${subject}.offline` as const)
      : (active || members) && failed
        ? (`people.${subject}.stale` as const)
        : null);
  const notice =
    message === null ? null : (
      <div
        role="alert"
        className={cn(
          "flex shrink-0 flex-wrap items-center gap-2 rounded-lg p-2",
          "bg-destructive/10 text-sm text-destructive",
          !directory && "mx-3 my-2",
        )}
      >
        {t(message)}
        {online ? (
          <Button
            size="sm"
            variant="secondary"
            disabled={working}
            onClick={() => {
              void refresh();
            }}
          >
            {t("people.refresh")}
          </Button>
        ) : null}
      </div>
    );
  return {
    active,
    room,
    local,
    archived: archived && opened !== null,
    destination,
    route,
    threads,
    busy,
    posting: online && room !== null && pendingWrite?.sendingTo === room,
    run,
    submit,
    api,
    inbox:
      (local !== null && isDirectReview(local)) ||
      (inbox !== null && inbox === room),
    setReview: (open) => {
      setInbox(open ? room : null);
    },
    review: (id) => {
      setInbox(id);
      openThread(id);
    },
    drafts,
    chat,
    stream,
    revisit: () => {
      setVisits((count) => count + 1);
    },
    rename,
    data: rooms.data,
    domain: federation.failed ? undefined : federation.data,
    contactPage,
    showContact,
    entry: (
      <FriendsButton
        home={home && settings === null}
        pending={pending}
        open={() => {
          // Settings can also be opened by shortcut from a contact detail.
          if (settings !== null) showContact("home");
          navigate("workspace", HOME);
        }}
      />
    ),
    notice: members ? null : notice,
    membersNotice: members ? notice : null,
  };
}

function FriendsButton({
  home,
  pending,
  open,
}: {
  readonly home: boolean;
  readonly pending: number;
  readonly open: () => void;
}) {
  const mobile = useContext(MobileNavigation);
  if (mobile) {
    return (
      <NavigationButton
        icon={UserRound}
        label={t("people.friends")}
        current={home}
        description={
          pending > 0 ? t("people.friends.pending", { count: pending }) : null
        }
        indicator={pending > 0 ? "waiting" : undefined}
        onClick={open}
      />
    );
  }
  return (
    <Tooltip
      label={
        pending > 0
          ? t("people.friends.pendingLabel", { count: pending })
          : t("people.friends")
      }
      align="start"
    >
      {(trigger) => (
        <Button
          {...trigger}
          variant="ghost"
          size="icon"
          aria-current={home ? "page" : undefined}
          className={cn("relative", home && "bg-selected text-foreground")}
          onClick={open}
        >
          <Users aria-hidden="true" className="size-4" />
          {pending > 0 ? (
            <span
              aria-hidden="true"
              className="
                absolute top-0.5 right-0.5 h-2 w-2 rounded-full bg-waiting
              "
            />
          ) : null}
        </Button>
      )}
    </Tooltip>
  );
}

export function PrivateRequests({
  people,
  bot,
}: {
  readonly people: PeopleView;
  readonly bot: Bot;
}) {
  const { data, busy, run } = people;
  const waiting = useMemo(() => {
    if (!data?.pending.length) return [];
    const groups = [];
    for (const local of data.rooms) {
      const pending = data.pending.filter((item) =>
        pendingForBot(local, item, bot.id),
      );
      if (pending.length > 0) groups.push({ local, pending });
    }
    return groups;
  }, [bot.id, data]);
  if (data === null) return null;
  return (
    <div
      className="
        flex max-h-1/2 shrink-0 flex-col gap-2 overflow-y-auto
        overscroll-contain px-3
        empty:hidden
        lg:pt-12
      "
    >
      {waiting.map(({ local, pending }) => (
        <Inbox
          key={local.room.id}
          local={local}
          pending={pending}
          run={run}
          busy={busy}
        />
      ))}
    </div>
  );
}

export function PeoplePane({
  people,
  engine,
  navigation,
  onListed,
}: {
  readonly people: PeopleView;
  readonly engine: Engine;
  readonly navigation: ReactNode;
  /** The open chat was hidden from the list or shown there again. */
  readonly onListed?: ((id: number, hidden: boolean) => void) | undefined;
}) {
  const { api, data, route, room, threads, submit, run, busy } = people;
  const pane = useRef<HTMLElement>(null);
  const directoryTop = useRef(0);
  const { contactPage, showContact } = people;
  const openContact = useCallback(
    (next: Destination) => {
      if (contactPage === "home" && pane.current !== null) {
        directoryTop.current = pane.current.scrollTop;
      }
      showContact(next);
    },
    [contactPage, showContact],
  );
  // The directory and its child pages share a scrollport, not a position.
  // Focusing a visible heading alone can leave part of the Back button cut off.
  useLayoutEffect(() => {
    if (pane.current !== null) {
      pane.current.scrollTop =
        contactPage === "home" ? directoryTop.current : 0;
    }
  }, [contactPage]);
  const loading = people.notice === null &&
    (route === HOME ? api === null : data === null) && (
      <p role="status" className="text-muted-foreground">
        {t(route === HOME ? "people.friends.loading" : "people.chat.loading")}
      </p>
    );

  if (room !== null) {
    const { local, destination } = people;
    const request = destination?.kind === "request" ? destination.target : null;
    if (data !== null && local !== null && isDirectReview(local)) {
      return (
        <section
          key={room}
          aria-label={t("people.review")}
          className="flex min-h-0 min-w-0 flex-1 flex-col chat-pane"
        >
          <header
            className="
              flex shrink-0 items-center
              max-lg:pane-header
              lg:min-h-12 lg:gap-2 lg:px-6 lg:titlebar-pt-3
            "
          >
            {navigation}
            <h2 className="text-lg font-semibold">{t("people.review")}</h2>
          </header>
          {people.notice}
          <div
            className="
              mx-auto min-h-0 w-full thread-width flex-1 scroll-bottom
              overflow-y-auto overscroll-contain px-3 pt-2
              sm:px-6
            "
          >
            <Inbox
              local={local}
              pending={data.pending}
              run={run}
              busy={busy}
              request={request}
            />
          </div>
        </section>
      );
    }
    const thread = threads.find((entry) => entry.id === room);
    return (
      <section
        key={room}
        aria-label={thread?.title ?? t("people.chat")}
        className="flex min-h-0 min-w-0 flex-1 flex-col chat-pane"
      >
        {data === null || local === null || thread === undefined ? (
          <>
            <header
              className="
                flex shrink-0 items-center
                max-lg:pane-header
                lg:min-h-12 lg:gap-2 lg:px-3
              "
            >
              {navigation}
              <h2 className="text-lg font-semibold">{t("people.chat")}</h2>
            </header>
            {people.notice}
            <div
              className="
                min-h-0 scroll-bottom overflow-y-auto overscroll-contain px-4
              "
            >
              {data === null ? loading : <p>{t("people.chat.unavailable")}</p>}
            </div>
          </>
        ) : (
          <Room
            api={api}
            engine={engine}
            chat={people.chat}
            stream={people.stream}
            rename={(title) => people.rename(room, title)}
            onListed={onListed}
            bots={engine.bots}
            thread={thread}
            navigation={navigation}
            notifications={
              local.room.status === "active" && people.active ? (
                <ChatNotifications
                  engineKey={engine.key}
                  chat={`room:${room}`}
                />
              ) : null
            }
            notice={people.notice}
            local={local}
            pending={people.archived ? NO_REQUESTS : data.pending}
            archived={
              people.archived ? (
                <ArchivedBar
                  engine={engine}
                  chat={placeOf(engine.tree, people.chat, room)}
                />
              ) : undefined
            }
            run={run}
            submit={submit}
            busy={busy}
            posting={people.posting}
            drafts={people.drafts}
            inbox={people.inbox}
            onReview={people.setReview}
            request={request}
            message={
              destination?.kind === "request"
                ? null
                : (destination?.target ?? null)
            }
          />
        )}
      </section>
    );
  }

  const root = api === null || contactPage === "home";
  const title = t("people.friends");
  const reviewButton = (id: string, title: string) => (
    <Button
      key={id}
      variant="secondary"
      className="min-w-0 justify-start"
      onClick={() => {
        people.review(id);
      }}
    >
      <LockKeyhole aria-hidden="true" className="size-4" />
      <span className="truncate">{t("people.review.of", { title })}</span>
    </Button>
  );
  const notices = (
    <>
      {people.notice}
      {threads.map(({ id, title, pending }) =>
        pending ? reviewButton(id, title) : null,
      )}
      {data?.rooms.map((local) => {
        if (!isDirectReview(local) || local.room.status !== "active")
          return null;
        const { id, members } = local.room;
        const requester = members.find((member) => member.id !== local.me);
        if (!requester) return null;
        const bots = roomParticipants(members).map((bot) => bot.label);
        return reviewButton(
          id,
          `${memberLabel(requester, members)} → ${bots.join(", ")}`,
        );
      })}
    </>
  );

  return (
    <section
      ref={pane}
      aria-label={title}
      className={cn(
        "min-h-0 flex-1 overflow-y-auto overscroll-contain",
        root
          ? `
            pb-4
            lg:scroll-bottom
          `
          : "scroll-bottom",
      )}
    >
      <div
        className="
          mx-auto flex w-full flex-col gap-4 px-4
          lg:thread-width lg:px-6 lg:pt-8
        "
      >
        {api !== null ? (
          <Contacts
            key={api.accounts.me.id}
            destination={contactPage}
            online={engine.status === "online"}
            domain={people.domain}
            show={openContact}
            navigation={navigation}
            notices={notices}
            api={api}
            bots={engine.bots}
            onPair={engine.pair}
          />
        ) : (
          <>
            <div
              className="
                flex items-center
                max-lg:-mx-4 max-lg:tab-header
                lg:min-h-12 lg:gap-2
              "
            >
              {navigation}
              <h2
                className="
                  text-xl font-semibold
                  max-lg:text-2xl max-lg:tracking-tight
                "
              >
                {title}
              </h2>
            </div>
            {notices}
            {loading}
          </>
        )}
      </div>
    </section>
  );
}
