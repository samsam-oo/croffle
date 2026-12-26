import { ChevronLeft, ChevronRight, LockKeyhole, Users } from "lucide-react";
import { useCallback, useRef, useState } from "react";

import {
  Badge,
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../ui";
import type { Bot, Engine } from "../connection";
import { botLabels, displayLabels } from "../labels";
import { PlainText } from "../chat/PlainText";
import {
  load,
  post,
  problem,
  reminders,
  type Reminder,
  type Snapshot,
} from "./api";
import { ProfileForm, RoomForm } from "./Forms";
import { Room } from "./Room";
import type { Action, People, Result, Submit } from "./types";
import { usePoll } from "./usePoll";

interface Opening {
  room: string | null;
  opener: HTMLElement;
}

/** Nothing about the request enters the local chat's event log or composer. */
export function usePeople(engine: Engine, direct: Bot | null) {
  const { key, bots } = engine;
  const online = engine.status === "online";
  const [pairing, setPairing] = useState(key);
  const [pending, setPending] = useState<Reminder[]>([]);
  const [opening, setOpening] = useState<Opening | null>(null);
  if (pairing !== key) {
    setPairing(key);
    setOpening(null);
    setPending([]);
  }
  const read = useCallback(() => reminders(key), [key]);
  const accept = useCallback((next: Reminder[]) => {
    setPending((before) =>
      before.length === next.length &&
      before.every(
        ({ room, bot_id }, i) =>
          next[i]?.room === room && next[i].bot_id === bot_id,
      )
        ? before
        : next,
    );
  }, []);
  usePoll(online && opening === null, 20_000, read, accept);
  const reminder =
    direct === null
      ? undefined
      : pending.find(({ bot_id }) => bot_id === direct.id);
  return {
    entry: (
      <>
        <Button
          variant="ghost"
          aria-haspopup="dialog"
          className="w-full justify-start px-2 text-base text-foreground"
          onClick={(event) => {
            setOpening({ room: null, opener: event.currentTarget });
          }}
        >
          <Users aria-hidden="true" className="size-4" />
          People{" "}
          {pending.length > 0 ? (
            <Badge className="ml-auto" variant="waiting">
              {pending.length} pending
            </Badge>
          ) : null}
        </Button>
        {opening === null ? null : (
          <Dialog
            key={key}
            open
            onOpenChange={(next) => {
              if (!next) setOpening(null);
            }}
          >
            <Panel
              deviceKey={key}
              online={online}
              bots={bots}
              opening={opening}
            />
          </Dialog>
        )}
      </>
    ),
    notice:
      direct !== null && reminder !== undefined ? (
        <Button
          variant="secondary"
          size="sm"
          aria-haspopup="dialog"
          className="mx-3 mt-2 min-w-0"
          onClick={(event) => {
            setOpening({ room: reminder.room, opener: event.currentTarget });
          }}
        >
          <LockKeyhole aria-hidden="true" className="size-4 shrink-0" />
          <span className="truncate">
            {botLabels(bots).get(direct.id) ?? direct.name}
          </span>{" "}
          has a private question
          <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
        </Button>
      ) : null,
  };
}

type Page =
  "home" | "profile" | "create" | "join" | { room: string; inbox: boolean };

function Panel({
  deviceKey,
  online,
  bots,
  opening,
}: {
  readonly deviceKey: string;
  readonly online: boolean;
  readonly bots: readonly Bot[];
  readonly opening: Opening;
}) {
  const [page, setPage] = useState<Page>(
    opening.room === null ? "home" : { room: opening.room, inbox: true },
  );
  const [data, setData] = useState<People | null>(null);
  const [failed, setFailed] = useState(false);
  const [error, setError] = useState("");
  const [working, setWorking] = useState(false);
  // A validator never survives the dialog (or a change of pairing).
  const etag = useRef<string | null>(null);
  const read = useCallback(() => load(deviceKey, etag.current), [deviceKey]);
  const loaded = useCallback((reply: Snapshot | null) => {
    if (reply !== null) {
      etag.current = reply.etag;
      setData(reply.people);
    }
    setFailed(false);
  }, []);
  const unavailable = useCallback(() => {
    setFailed(true);
  }, []);
  const refresh = usePoll(online, 3_000, read, loaded, unavailable);
  const busy = working || !online;
  const show = (next: Page) => {
    setError("");
    setPage(next);
  };
  const perform = async (action: Action): Promise<Result> => {
    setWorking(true);
    setError("");
    try {
      const result = await post(deviceKey, action);
      if (action.op !== "preview" && action.op !== "invite") await refresh();
      if (result.room !== undefined) show({ room: result.room, inbox: false });
      if (action.op === "profile") show("home");
      return result;
    } finally {
      setWorking(false);
    }
  };
  const submit: Submit = (action, done) => {
    perform(action).then(done, (reason: unknown) => {
      setError(problem(reason, action));
    });
  };
  const run = async (action: Action) => {
    try {
      return await perform(action);
    } catch (reason) {
      setError(problem(reason, action));
      throw reason;
    }
  };
  const local =
    typeof page === "string"
      ? undefined
      : data?.rooms.find(({ room }) => room.id === page.room);
  const title =
    typeof page !== "string"
      ? (local?.room.title ?? "Shared room")
      : {
          home: "People",
          profile: "Edit profile",
          create: "Create room",
          join: "Join room",
        }[page];
  return (
    <DialogContent
      closeLabel="Close People"
      onCloseAutoFocus={(event) => {
        event.preventDefault();
        opening.opener.focus({ preventScroll: true });
      }}
      className="
        h-full max-h-full gap-0 overflow-hidden bg-background p-0
        sm:w-full
        md:h-5/6 md:w-5/6
        lg:w-2/3
        xl:w-1/2
      "
    >
      <div className="flex min-h-16 shrink-0 items-center gap-2 pr-16 pl-4">
        {page === "home" ? (
          <Users aria-hidden="true" className="size-5 shrink-0" />
        ) : (
          <Button
            variant="ghost"
            size="icon"
            aria-label="Back to People"
            disabled={working}
            onClick={() => {
              show("home");
            }}
          >
            <ChevronLeft aria-hidden="true" className="size-5" />
          </Button>
        )}
        <DialogTitle className="min-w-0 truncate">
          <bdi>
            <PlainText text={title} strict />
          </bdi>
        </DialogTitle>
        <DialogDescription className="sr-only">
          Shared rooms with people on other engines and their bots.
        </DialogDescription>
      </div>
      {!online || failed || error !== "" ? (
        <div
          role="alert"
          className="
            mx-3 mb-2 flex shrink-0 flex-wrap items-center gap-2 rounded-lg
            bg-destructive/10 p-2 text-sm text-destructive
          "
        >
          {!online
            ? "Offline. Reconnect to update People."
            : error || "Could not refresh People. Rooms may be out of date."}
          {online ? (
            <Button
              size="sm"
              variant="secondary"
              disabled={working}
              onClick={() => {
                setError("");
                void refresh();
              }}
            >
              Refresh
            </Button>
          ) : null}
        </div>
      ) : working ? (
        <p role="status" className="px-4 text-sm text-muted-foreground">
          Working…
        </p>
      ) : null}
      {data === null ? (
        online && !failed ? (
          <p role="status" className="p-4 text-muted-foreground">
            Loading People…
          </p>
        ) : null
      ) : typeof page === "object" ? (
        local === undefined ? (
          <p className="p-4">This room is not available.</p>
        ) : (
          <Room
            key={local.room.id}
            local={local}
            pending={data.pending.filter(({ room }) => room === page.room)}
            run={run}
            submit={submit}
            busy={busy}
            inbox={page.inbox}
          />
        )
      ) : (
        <div
          key={page}
          className="
            flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto
            overscroll-contain px-4 pb-6
          "
        >
          {data.profile === null || page === "profile" ? (
            <ProfileForm profile={data.profile} submit={submit} busy={busy} />
          ) : page === "home" ? (
            <Directory people={data} name={data.profile.name} show={show} />
          ) : (
            <RoomForm
              key={data.profile.name}
              mode={page}
              bots={bots}
              profile={data.profile}
              submit={submit}
              busy={busy}
            />
          )}
        </div>
      )}
    </DialogContent>
  );
}

function Directory({
  people,
  name,
  show,
}: {
  readonly people: People;
  readonly name: string;
  readonly show: (page: Page) => void;
}) {
  const rooms = people.rooms.map(({ room }) => room);
  const labels = displayLabels(rooms, ({ title }) => title);
  const counts = new Map<string, number>();
  for (const { room } of people.pending)
    counts.set(room, (counts.get(room) ?? 0) + 1);
  return (
    <>
      <div className="flex items-center gap-2">
        <p className="min-w-0 flex-1 wrap-anywhere">
          Your profile ·{" "}
          <bdi>
            <PlainText text={name} strict />
          </bdi>
        </p>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            show("profile");
          }}
        >
          Edit profile
        </Button>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          onClick={() => {
            show("create");
          }}
        >
          Create room
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            show("join");
          }}
        >
          Join room
        </Button>
      </div>
      {rooms.length === 0 ? (
        <p className="text-muted-foreground">
          Invite a friend with their own croffle engine, or join with their
          one-use invite.
        </p>
      ) : (
        <div className="flex flex-col gap-2">
          <h3 className="text-base font-semibold">Shared rooms</h3>
          {rooms.map(({ id, members, status }) => (
            <div
              key={id}
              className="
                flex flex-wrap items-center gap-1 rounded-xl bg-surface-raised
                px-2 py-1
              "
            >
              <Button
                variant="ghost"
                className="
                  min-w-0 flex-1 flex-col items-start gap-1 px-2 py-2
                  text-foreground
                "
                onClick={() => {
                  show({ room: id, inbox: false });
                }}
              >
                <span className="max-w-full truncate">
                  <bdi>
                    <PlainText text={labels.get(id) ?? ""} strict />
                  </bdi>
                </span>
                <span className="text-xs text-muted-foreground">
                  {status === "open"
                    ? "Inviting"
                    : status === "active"
                      ? "Active"
                      : "Closed"}{" "}
                  · {members.length}{" "}
                  {members.length === 1 ? "person" : "people"}
                </span>
              </Button>
              {counts.has(id) ? (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    show({ room: id, inbox: true });
                  }}
                >
                  <LockKeyhole aria-hidden="true" className="size-4" /> Private
                  inbox ({counts.get(id)})
                </Button>
              ) : null}
            </div>
          ))}
          {rooms.filter(({ status }) => status === "closed").length === 32 ? (
            <p className="text-sm text-muted-foreground">
              Only the latest 32 closed rooms are shown.
            </p>
          ) : null}
        </div>
      )}
    </>
  );
}
