import { ChevronRight, UserRoundPlus } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  CheckboxRow,
  Dialog,
  DialogBody,
  DialogCancel,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PlainText } from "../chat/PlainText";
import { reveal } from "../chat/text";
import type { Bot } from "../connection";
import { displayLabels } from "../labels";
import { handle } from "./address";
import { olderServers } from "./api";
import { ProfileAvatar } from "./ProfileAvatar";
import {
  MAX_ROOM_BOTS,
  MAX_ROOM_PEOPLE,
  activeMembers,
  freshChat,
  roomBot,
  roomBots,
  type Local,
  type PeopleApi,
  type Seat,
} from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly local: Local;
  readonly bots: readonly Bot[];
  readonly blocked: boolean;
}

interface Person {
  readonly id: string;
  /** Null for this account. */
  readonly handle: string | null;
  readonly name: string | null;
  readonly avatar?: string;
  readonly labels: ReadonlyMap<number, string>;
}

function visible(name: string) {
  return reveal(name, true)
    .map((part) => (part.hidden ? part.code : part.text))
    .join("");
}

function options(
  { me, room }: Local,
  known: readonly Seat[],
  bots: Props["bots"],
  contacts: PeopleApi["contacts"],
) {
  // Existing seats keep their room names, even for bots that aren't shared
  // in Friends. Only the directory can offer additional bots or private Ask.
  function labels(
    user: string,
    available: readonly Pick<Bot, "id" | "name">[],
  ) {
    const ids = known.find((seat) => seat.user === user)?.bot_ids;
    const member = room.members.find((person) => person.id === user);
    if (!ids?.length || !member)
      return displayLabels(available, (bot) => visible(bot.name));
    const choices: Pick<Bot, "id" | "name">[] = [];
    for (const id of ids) {
      const bot = roomBot(member, member.bots ? id : undefined);
      if (bot && (!room.direct || available.some((item) => item.id === id)))
        choices.push({ id, name: bot.name });
    }
    for (const bot of available) {
      if (!ids.includes(bot.id)) choices.push(bot);
    }
    return displayLabels(choices, (bot) => visible(bot.name));
  }

  const people = new Map<string, Person>();
  people.set(me, {
    id: me,
    handle: null,
    name: null,
    labels: labels(me, bots),
  });
  for (const friend of contacts) {
    if (friend.relation !== "friend") continue;
    people.set(friend.id, {
      id: friend.id,
      handle: handle(friend.username),
      name: visible(friend.name),
      avatar: friend.avatar,
      labels: labels(friend.id, friend.bots),
    });
  }
  return people;
}

/** The title, and what stays in sight over the choices. */
function PickerHeader({
  role,
  note,
  children,
}: {
  readonly role: "alert" | "status";
  readonly note: ReactNode;
  readonly children?: ReactNode;
}) {
  return (
    <DialogHeader>
      <DialogTitle>{t("people.expand")}</DialogTitle>
      <DialogDescription role={role}>{note}</DialogDescription>
      {children}
    </DialogHeader>
  );
}

function Picker({
  api,
  local,
  bots,
  blocked: locked,
  known,
  saving,
  setSaving,
  reload,
  complete,
}: Props & {
  readonly known: readonly Seat[];
  readonly saving: boolean;
  readonly setSaving: (saving: boolean) => void;
  readonly reload: () => void;
  readonly complete: (separate: boolean) => void;
}) {
  const { room, me } = local;
  const { contacts } = api;
  const current = useMemo(
    () => options(local, known, bots, contacts),
    [local, known, bots, contacts],
  );
  const [people] = useState(current);
  const [members, setMembers] = useState(known);
  const [inviteOwner, setInviteOwner] = useState(false);
  const [error, setError] = useState<PlainKey | null>(null);
  /** Whose servers are too old for these choices. */
  const [older, setOlder] = useState("");
  // A post leaves the roster browsable, but both kinds of writes must wait.
  const blocked = locked || saving;
  const busy = blocked || api.busy;
  const directOwner = room.direct
    ? known.find(({ user }) => user !== me)?.user
    : undefined;
  const own = members.find(({ user }) => user === me)?.bot_ids ?? [];
  const others = members.filter(({ user }) => user !== me);
  const required = own.length > 0 || members.length > known.length;
  const separate = room.direct === true && (inviteOwner || required);
  const count = members.reduce((total, seat) => total + seat.bot_ids.length, 0);
  const audience = activeMembers(room.members);
  const changed =
    separate ||
    members.length !== known.length ||
    members.some(
      (seat, index) => seat.bot_ids.length !== known[index]?.bot_ids.length,
    );
  // An unrelated post must not interrupt consent. A different audience,
  // renumbered namesake or unavailable choice must never inherit that consent.
  const stale =
    audience.length !== known.length ||
    known.some(({ user, bot_ids }) => {
      const member = audience.find(({ id }) => id === user);
      return (
        !member ||
        roomBots(member).length !== bot_ids.length ||
        member.bots?.some(({ id }) => !bot_ids.includes(id))
      );
    }) ||
    members.some(({ user, bot_ids }) => {
      const before = people.get(user);
      const now = current.get(user);
      if (!before || !now) return true;
      return (
        before.handle !== now.handle ||
        before.name !== now.name ||
        bot_ids.some(
          (id) =>
            !now.labels.has(id) || before.labels.get(id) !== now.labels.get(id),
        )
      );
    });
  if (stale && !saving)
    return (
      <>
        <PickerHeader role="alert" note={t("people.expand.changed")} />
        <DialogFooter>
          <Button disabled={blocked} onClick={reload}>
            {t("people.expand.reload")}
          </Button>
        </DialogFooter>
      </>
    );
  async function send() {
    setSaving(true);
    setError(null);
    setOlder("");
    try {
      await api.social(
        separate
          ? freshChat(others, own, "")
          : { op: "expand", room: room.id, known, members, history: true },
        (_, key = "people.problem.unconfirmed") => {
          setError(key);
        },
      );
      complete(separate);
    } catch (reason) {
      // The reason is announced through `setError`.
      setOlder(olderServers(reason) ?? "");
    } finally {
      setSaving(false);
    }
  }
  const choices = [];
  for (const person of people.values()) {
    const { id: user, labels } = person;
    const handle = person.handle ?? t("people.you");
    const name = person.name ?? handle;
    const initial = known.find((seat) => seat.user === user);
    const selected = members.find((seat) => seat.user === user);
    const full = !selected && members.length >= MAX_ROOM_PEOPLE;
    const owner = user === directOwner;
    if (!initial || owner) {
      choices.push(
        <CheckboxRow
          key={user}
          media={
            <ProfileAvatar
              name={name}
              avatar={current.get(user)?.avatar ?? ""}
            />
          }
          label={`${name} · ${handle}`}
          detail={
            owner && initial
              ? t("people.expand.separate", {
                  bots: initial.bot_ids.map((id) => labels.get(id)).join(", "),
                })
              : room.members.some(({ id }) => id === user)
                ? t("people.expand.left")
                : undefined
          }
          checked={owner ? separate : selected !== undefined}
          disabled={blocked || full || (owner && required)}
          onCheckedChange={(checked) => {
            if (owner) setInviteOwner(checked);
            else
              setMembers(
                checked
                  ? [...members, { user, bot_ids: [] }]
                  : members.filter((seat) => seat.user !== user),
              );
          }}
        />,
      );
    }
    for (const [id, label] of labels) {
      if (initial?.bot_ids.includes(id)) continue;
      const checked = selected?.bot_ids.includes(id) ?? false;
      choices.push(
        <CheckboxRow
          key={`${user}:${String(id)}`}
          media={
            <BotAvatar
              name={label}
              botId={user === me ? id : undefined}
              size="sm"
            />
          }
          label={`${label} · ${handle}`}
          checked={checked}
          disabled={blocked || full || (!checked && count >= MAX_ROOM_BOTS)}
          onCheckedChange={(add) => {
            if (!selected) setMembers([...members, { user, bot_ids: [id] }]);
            else
              setMembers(
                members.map((seat) =>
                  seat === selected
                    ? {
                        user,
                        bot_ids: add
                          ? [...seat.bot_ids, id]
                          : seat.bot_ids.filter((item) => item !== id),
                      }
                    : seat,
                ),
              );
          }}
        />,
      );
    }
  }
  return (
    <>
      <PickerHeader
        role="status"
        note={
          <>
            {room.direct && !separate
              ? t("people.expand.private")
              : t("people.roster.seats", {
                  count: members.length,
                  limit: MAX_ROOM_PEOPLE,
                })}{" "}
            · {t("people.expand.bots", { count, limit: MAX_ROOM_BOTS })}
            {!separate && !room.direct && changed ? (
              <span className="block">{t("people.expand.history")}</span>
            ) : null}
          </>
        }
      >
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {older === "" ? (
              t(error)
            ) : (
              <PlainText
                text={t("people.expand.older", { names: older })}
                strict
              />
            )}
          </p>
        ) : null}
      </PickerHeader>
      <DialogBody>
        {choices.length ? (
          <div className="flex flex-col gap-1">{choices}</div>
        ) : (
          <p>{t("people.expand.none")}</p>
        )}
      </DialogBody>
      <DialogFooter>
        <DialogCancel disabled={saving} />
        {error ? (
          <Button disabled={blocked} variant="secondary" onClick={reload}>
            {t("people.expand.reload")}
          </Button>
        ) : null}
        <Button
          disabled={!changed || busy}
          onClick={() => {
            void send();
          }}
        >
          {t(
            separate
              ? "people.expand.start"
              : room.direct
                ? "people.expand.addBots"
                : "people.expand.add",
          )}
        </Button>
      </DialogFooter>
    </>
  );
}

type Load =
  | { status: "loading" | "failed" | "expanded" }
  | { status: "ready"; known: Seat[] };

export function ExpandPicker({
  onExpanded,
  ...props
}: Props & { readonly onExpanded: () => void }) {
  const { local, api, blocked } = props;
  const [load, setLoad] = useState<Load | null>(null);
  const [saving, setSaving] = useState(false);
  // Only return from details if the same picker is still open on success.
  useEffect(() => {
    if (load?.status === "expanded") onExpanded();
  }, [load, onExpanded]);
  function open() {
    const request = { status: "loading" } as const;
    setLoad(request);
    function finish(result: Load) {
      setLoad((pending) => (pending === request ? result : pending));
    }
    api.roster(local.room.id).then(
      (known) => {
        finish({ status: "ready", known });
      },
      () => {
        finish({ status: "failed" });
      },
    );
  }
  return (
    <Dialog
      open={load !== null && load.status !== "expanded"}
      onOpenChange={(show) => {
        if (show) open();
        else setLoad(null);
      }}
    >
      {/* Inset, so that its hover fits the card's corners, also when no
          member follows it. */}
      <div className="p-1">
        <DialogTrigger asChild>
          <Button
            className="
              w-full gap-3 rounded-xl px-3 py-2 text-left text-lg
              whitespace-normal text-foreground
            "
            variant="ghost"
            disabled={blocked}
          >
            <span
              className="
                flex h-10 w-10 shrink-0 items-center justify-center rounded-full
                bg-primary/10 text-primary
              "
            >
              <UserRoundPlus aria-hidden="true" className="size-5" />
            </span>
            <span className="min-w-0 flex-1 wrap-anywhere">
              {t("people.expand")}
            </span>
            <ChevronRight
              aria-hidden="true"
              className="size-5 shrink-0 text-muted-foreground"
            />
          </Button>
        </DialogTrigger>
      </div>
      <DialogContent size="drawer" aria-busy={saving || undefined}>
        {load?.status === "ready" ? (
          <Picker
            {...props}
            known={load.known}
            saving={saving}
            setSaving={setSaving}
            reload={open}
            complete={(separate) => {
              setLoad((pending) =>
                pending !== load
                  ? pending
                  : separate
                    ? null
                    : { status: "expanded" },
              );
            }}
          />
        ) : load?.status === "failed" ? (
          <>
            <PickerHeader role="alert" note={t("people.expand.failed")} />
            <DialogFooter>
              <Button disabled={blocked} onClick={open}>
                {t("common.tryAgain")}
              </Button>
            </DialogFooter>
          </>
        ) : (
          <PickerHeader role="status" note={t("people.expand.loading")} />
        )}
      </DialogContent>
    </Dialog>
  );
}
