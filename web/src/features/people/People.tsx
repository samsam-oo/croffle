import { ChevronLeft, LockKeyhole, Users } from "lucide-react";
import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { Button, cn, Tooltip } from "../../ui";
import { PlainText } from "../chat/PlainText";
import type { Bot, Engine } from "../connection";
import { botLabels } from "../labels";
import { currentRoute, navigate } from "../shell/navigation";
import {
  accounts,
  changeAccount,
  changeContacts,
  contacts,
  directoryProblem,
  load,
  post,
  problem,
} from "./api";
import { Contacts } from "./Contacts";
import { Delegation } from "./Delegation";
import { RoomForm } from "./Forms";
import { Inbox } from "./Inbox";
import { Room } from "./Room";
import { useThreads, type SharedThread } from "./threads";
import type { Action, People, PeopleApi, Result, Submit } from "./types";
import { usePoll } from "./usePoll";

const HOME = "people";
const OTHER = "people/other";
const CREATE = "people/create";
const JOIN = "people/join";

function show(page: string) {
  navigate("chat", page);
}

export function openThread(id: string) {
  show(`shared/${id}`);
}

interface PeopleView {
  active: boolean;
  room: string | null;
  route: string | null;
  threads: SharedThread[];
  busy: boolean;
  run: (action: Action) => Promise<Result>;
  submit: Submit;
  chat: (user: string, bot: number, via: number) => Promise<string>;
  api: PeopleApi | null;
  data: People | null;
  entry: ReactNode;
  notice: ReactNode;
  review: (id: string) => void;
  inbox: boolean;
}

/** The workspace, and thus all account data, is keyed by the pairing. No
 * shared message or private request enters a bot's event log or composer. */
export function usePeople(engine: Engine, route: string | null): PeopleView {
  const { key } = engine;
  const preview =
    import.meta.env.DEV && window.location.hash === "#design-preview-app";
  const online = engine.status === "online" && !preview;
  const opened = /^shared\/([a-f0-9]{32})$/.exec(route ?? "")?.[1] ?? null;
  const directory =
    route === HOME || route === OTHER || route === CREATE || route === JOIN;
  // Behind the list on a phone keep the draft, but stop marking messages read.
  const [selected, setSelected] = useState(opened);
  const room = route === "list" ? selected : opened;
  if (selected !== room) setSelected(room);
  const [inbox, setInbox] = useState<string | null>(null);
  const active = directory || opened !== null;
  const rooms = usePoll(key, online, active, load);
  const users = usePoll(key, online, directory, accounts);
  const social = usePoll(key, online, directory, contacts);
  const threads = useThreads(rooms.data, social.data, opened);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const [page, setPage] = useState(route);
  if (page !== route) {
    setPage(route);
    setError("");
    if (room !== inbox) setInbox(null);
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
    setError("");
    await Promise.all([rooms.refresh(), users.refresh(), social.refresh()]);
  };
  // A late reply must not take over a page or pairing opened in the meantime.
  const change = async <T,>(
    write: () => Promise<T>,
    explain: (reason: unknown) => string,
    done?: (result: T) => void,
  ): Promise<T> => {
    if (!isMounted() || !online) throw new Error("Disconnected");
    const source = currentRoute().chat;
    setError("");
    setWorking(true);
    try {
      const result = await write();
      if (isMounted() && currentRoute().chat === source) done?.(result);
      return result;
    } catch (reason) {
      if (isMounted() && currentRoute().chat === source)
        setError(explain(reason));
      throw reason;
    } finally {
      setWorking(false);
    }
  };
  const run = (action: Action) =>
    change(
      async () => {
        const reply = await post(key, action);
        if (action.op !== "preview" && action.op !== "invite")
          await rooms.refresh();
        return reply;
      },
      (reason) => problem(reason, action),
      ({ room }) => {
        if (room !== undefined) openThread(room);
      },
    );
  const submit: Submit = (action, done) => {
    // Errors are already announced by change; leave the form intact.
    run(action).then(done, () => undefined);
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
                else if (action.op === "update")
                  await Promise.all([users.refresh(), rooms.refresh()]);
                else if (action.op !== "pair") await users.refresh();
                return reply;
              },
              (reason) => directoryProblem(reason, action),
            ),
          social: async (action) => {
            await change(
              async () => {
                const id = await changeContacts(key, action);
                if (action.op === "chat") await rooms.refresh();
                else if (
                  action.op === "share" ||
                  action.op === "block" ||
                  action.op === "remove"
                ) {
                  await Promise.all([social.refresh(), rooms.refresh()]);
                } else await social.refresh();
                return id;
              },
              (reason) => directoryProblem(reason, action),
              (id) => {
                if (id !== null) openThread(id);
              },
            );
          },
        };
  const chat = (user: string, bot_id: number, via: number) => {
    const action = {
      op: "chat",
      members: [{ user, bot_id }],
      bot_id: via,
      title: "",
    } as const;
    return change(
      () => changeContacts(key, action),
      (reason) => directoryProblem(reason, action),
    );
  };
  const pending =
    (rooms.data?.pending.length ?? 0) +
    (social.data?.filter(({ relation }) => relation === "incoming").length ??
      0);
  const failed = route === HOME ? users.failed || social.failed : rooms.failed;
  const notice =
    error ||
    (active && !online
      ? preview
        ? "People is unavailable in the design preview."
        : "Offline. Reconnect to update People."
      : active && failed
        ? "Could not refresh People. Details may be out of date."
        : "");
  return {
    active,
    room,
    route,
    threads,
    busy,
    run,
    submit,
    chat,
    api,
    inbox: inbox !== null && inbox === room,
    review: (id) => {
      setInbox(id);
      openThread(id);
    },
    data: rooms.data,
    entry: (
      <Tooltip
        label={pending > 0 ? `People, ${String(pending)} pending` : "People"}
        align="start"
      >
        {(trigger) => (
          <Button
            {...trigger}
            variant="ghost"
            size="icon"
            aria-current={directory ? "page" : undefined}
            className={cn(
              "relative",
              directory && "bg-selected text-foreground",
            )}
            onClick={() => {
              show(HOME);
            }}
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
    ),
    notice:
      notice === "" ? null : (
        <div
          role="alert"
          className={cn(
            "flex shrink-0 flex-wrap items-center gap-2 rounded-lg p-2",
            "bg-destructive/10 text-sm text-destructive",
            !directory && "mx-3 my-2",
          )}
        >
          {notice}
          {online ? (
            <Button
              size="sm"
              variant="secondary"
              disabled={working}
              onClick={() => {
                void refresh();
              }}
            >
              Refresh
            </Button>
          ) : null}
        </div>
      ),
  };
}

export function PrivateRequests({
  people,
  bot,
  bots,
}: {
  readonly people: PeopleView;
  readonly bot: Bot;
  readonly bots: readonly Bot[];
}) {
  const { data, api, busy, run, chat } = people;
  const waiting = useMemo(
    () =>
      data?.rooms.filter(
        (local) =>
          local.bot_id === bot.id &&
          data.pending.some(({ room }) => room === local.room.id),
      ),
    [bot.id, data],
  );
  const name = useMemo(
    () => botLabels(bots).get(bot.id) ?? bot.name,
    [bots, bot.id, bot.name],
  );
  if (data === null || waiting === undefined) return null;
  return (
    <div
      className="
        flex max-h-1/2 shrink-0 flex-col gap-2 overflow-y-auto
        overscroll-contain px-3
        empty:hidden
      "
    >
      {waiting.map((local) => (
        <Inbox
          key={local.room.id}
          local={local}
          pending={data.pending}
          run={run}
          busy={busy}
        />
      ))}
      {api === null ? null : (
        <Delegation
          botId={bot.id}
          botName={name}
          rooms={data.rooms}
          contacts={api.contacts}
          busy={busy}
          run={run}
          chat={chat}
        />
      )}
    </div>
  );
}

export function PeoplePane({
  people,
  engine,
  navigation,
  onBot,
}: {
  readonly people: PeopleView;
  readonly engine: Engine;
  readonly navigation: ReactNode;
  readonly onBot: (id: number) => void;
}) {
  const { api, data, route, room, threads, submit, run, busy } = people;
  const loading = people.notice === null &&
    (route === HOME ? api === null : data === null) && (
      <p role="status" className="text-muted-foreground">
        Loading People&#8230;
      </p>
    );

  if (room !== null) {
    const local = data?.rooms.find((local) => local.room.id === room);
    const title =
      threads.find((thread) => thread.id === room)?.title ?? "Shared chat";
    return (
      <section aria-label={title} className="flex min-h-0 flex-1 flex-col">
        <div className="flex min-h-16 shrink-0 items-center gap-2 px-4">
          {navigation}
          <Users aria-hidden="true" className="size-5 shrink-0" />
          <h2 className="min-w-0 truncate text-lg font-semibold">
            <bdi>
              <PlainText text={title} strict />
            </bdi>
          </h2>
        </div>
        {people.notice}
        {data === null ? (
          <div className="px-4">{loading}</div>
        ) : local === undefined ? (
          <p className="p-4">This chat is not available.</p>
        ) : (
          <Room
            key={room}
            local={local}
            pending={data.pending.filter((item) => item.room === room)}
            run={run}
            submit={submit}
            busy={busy}
            inbox={people.inbox}
          />
        )}
      </section>
    );
  }

  const home = route === HOME;
  const title = home
    ? "People"
    : route === OTHER
      ? "Other engines"
      : route === CREATE
        ? "Create room"
        : "Join room";
  const notices = (
    <>
      {people.notice}
      {home &&
        threads.map(({ id, title, pending }) =>
          pending ? (
            <Button
              key={id}
              variant="secondary"
              className="min-w-0 justify-start"
              onClick={() => {
                people.review(id);
              }}
            >
              <LockKeyhole aria-hidden="true" className="size-4" />
              <span className="truncate">Private request · {title}</span>
            </Button>
          ) : null,
        )}
    </>
  );

  return (
    <section
      aria-label={title}
      className="min-h-0 flex-1 overflow-y-auto overscroll-contain"
    >
      <div
        className="
          mx-auto flex w-full thread-width flex-col gap-4 px-4 pt-3 safe-bottom
          sm:px-6 sm:pt-8
        "
      >
        {home && api !== null ? (
          <Contacts
            key={api.accounts.me.id}
            navigation={navigation}
            notices={notices}
            api={api}
            bots={engine.bots}
            onBot={onBot}
            onPair={engine.pair}
            onExternal={() => {
              show(OTHER);
            }}
          />
        ) : (
          <>
            <div className="flex min-h-12 items-center gap-2">
              {navigation}
              {!home && (
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={
                    route === OTHER ? "Back to People" : "Back to other engines"
                  }
                  onClick={() => {
                    show(route === OTHER ? HOME : OTHER);
                  }}
                >
                  <ChevronLeft aria-hidden="true" className="size-5" />
                </Button>
              )}
              <h2 className="text-xl font-semibold">{title}</h2>
            </div>
            {notices}
            {loading}
            {home ? (
              data !== null && people.notice !== null ? (
                <Button
                  variant="secondary"
                  className="self-start"
                  onClick={() => {
                    show(OTHER);
                  }}
                >
                  Other engines
                </Button>
              ) : null
            ) : route === OTHER ? (
              <>
                <p className="text-muted-foreground">
                  Invite someone with their own croffle engine, or join with a
                  one-use invite. Your rooms appear in Chats.
                </p>
                <div className="flex flex-wrap gap-2">
                  <Button
                    onClick={() => {
                      show(CREATE);
                    }}
                  >
                    Create room
                  </Button>
                  <Button
                    variant="secondary"
                    onClick={() => {
                      show(JOIN);
                    }}
                  >
                    Join room
                  </Button>
                </div>
              </>
            ) : data === null ? null : (
              <RoomForm
                key={data.profile.name}
                mode={route === CREATE ? "create" : "join"}
                bots={engine.bots}
                profile={data.profile}
                submit={submit}
                busy={busy}
              />
            )}
          </>
        )}
      </div>
    </section>
  );
}
