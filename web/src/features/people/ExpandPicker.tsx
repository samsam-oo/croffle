import { UserRoundPlus } from "lucide-react";
import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";

import {
  Button,
  CheckboxRow,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Tooltip,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { MAX_FRIENDS } from "../chat/recipients";
import { reveal } from "../chat/text";
import type { Bot } from "../connection";
import { displayLabels } from "../labels";
import { handle } from "./address";
import { ProfileAvatar } from "./ProfileAvatar";
import {
  MAX_ROOM_BOTS,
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
  readonly handle: string;
  readonly name: string;
  readonly avatar: string;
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
    handle: "You",
    name: "You",
    avatar: "",
    labels: labels(me, bots),
  });
  for (const friend of contacts) {
    if (
      friend.relation !== "friend" ||
      room.members.some(
        (member) => member.id === friend.id && member.left_after !== undefined,
      )
    )
      continue;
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

function Review({
  people,
  members,
  me,
  direct,
  busy,
  blocked,
  back,
  send,
}: {
  readonly people: ReadonlyMap<string, Person>;
  readonly members: readonly Seat[];
  readonly me: string;
  readonly direct: boolean;
  readonly busy: boolean;
  readonly blocked: boolean;
  readonly back: () => void;
  readonly send: () => void;
}) {
  const description = useId();
  const warning = useRef<HTMLParagraphElement>(null);
  useLayoutEffect(() => {
    warning.current?.focus();
  }, []);
  return (
    <>
      <div
        id={description}
        className="flex flex-col gap-3 text-sm wrap-anywhere"
      >
        <DialogDescription
          ref={warning}
          tabIndex={-1}
          className="font-medium text-foreground"
        >
          {direct
            ? "New bots see only their own exchanges. Their owner can’t read this chat."
            : "New people and bots get the full chat history without further approval."}
        </DialogDescription>
        <ul aria-label="After adding" className="flex flex-col gap-1">
          {members.map(({ user, bot_ids }) => {
            const person = people.get(user);
            return (
              <li key={user}>
                <span className="font-medium">
                  {direct && user !== me ? "Bots shared by " : null}
                  {person?.handle}
                </span>
                {bot_ids.length ? ": " : null}
                {bot_ids.map((id, i) => (
                  <span key={id}>
                    {i ? ", " : null}
                    <bdi>{person?.labels.get(id)}</bdi>
                  </span>
                ))}
              </li>
            );
          })}
        </ul>
        {members.some(
          ({ user, bot_ids }) => user === me && bot_ids.length > 0,
        ) ? (
          <p>
            Everyone here can ask your bots in this chat. Replies use your AI
            quota and may reveal private memory.
          </p>
        ) : null}
      </div>
      <DialogFooter>
        <Button variant="secondary" disabled={blocked} onClick={back}>
          Back
        </Button>
        <Button disabled={busy} aria-describedby={description} onClick={send}>
          {direct ? "Add bots" : "Add and share history"}
        </Button>
      </DialogFooter>
    </>
  );
}

function Picker({
  api,
  local,
  bots,
  blocked: locked,
  known,
  reload,
  close,
}: Props & {
  readonly known: readonly Seat[];
  readonly reload: () => void;
  readonly close: () => void;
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
  const [review, setReview] = useState(false);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  // A post leaves the roster browsable, but both kinds of writes must wait.
  const blocked = locked || saving;
  const busy = blocked || api.busy;
  const reviewButton = useRef<HTMLButtonElement>(null);
  const returning = useRef(false);
  useLayoutEffect(() => {
    if (!review && returning.current) {
      returning.current = false;
      reviewButton.current?.focus();
    }
  }, [review]);
  const directOwner = room.direct
    ? known.find(({ user }) => user !== me)?.user
    : undefined;
  const own = members.find(({ user }) => user === me)?.bot_ids ?? [];
  const others = members.filter(({ user }) => user !== me);
  const required = own.length > 0 || members.length > known.length;
  const separate = room.direct === true && (inviteOwner || required);
  const count = members.reduce((total, seat) => total + seat.bot_ids.length, 0);
  const audience = activeMembers(room.members);
  // Historical seats still occupy space in the immutable room roster.
  const peopleLimit = MAX_FRIENDS + 1 - (room.members.length - audience.length);
  const botLimit = room.members.reduce(
    (limit, member) =>
      member.left_after === undefined ? limit : limit - roomBots(member).length,
    MAX_ROOM_BOTS,
  );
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
        <DialogDescription role="alert">
          Members or bot access changed. Reload your choices.
        </DialogDescription>
        <DialogFooter>
          <Button disabled={blocked} onClick={reload}>
            Reload choices
          </Button>
        </DialogFooter>
      </>
    );
  async function send() {
    setSaving(true);
    setError("");
    try {
      await api.social(
        separate
          ? freshChat(others, own, "")
          : { op: "expand", room: room.id, known, members, history: true },
        setError,
      );
      close();
    } catch {
      returning.current = review;
      setSaving(false);
      setReview(false);
    }
  }
  if (review) {
    return (
      <Review
        people={people}
        members={members}
        me={me}
        direct={room.direct === true}
        busy={busy}
        blocked={blocked}
        back={() => {
          returning.current = true;
          setReview(false);
        }}
        send={() => {
          void send();
        }}
      />
    );
  }
  const choices = [];
  for (const person of people.values()) {
    const { id: user, handle, name, labels } = person;
    const initial = known.find((seat) => seat.user === user);
    const selected = members.find((seat) => seat.user === user);
    const full = !selected && members.length >= peopleLimit;
    const owner = user === directOwner;
    if (!initial || owner) {
      choices.push(
        <CheckboxRow
          key={user}
          media={<ProfileAvatar name={name} avatar={person.avatar} />}
          label={`${name} · ${handle}`}
          detail={
            owner && initial
              ? `Separate group with ${initial.bot_ids.map((id) => labels.get(id)).join(", ")}`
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
          media={<BotAvatar name={label} size="sm" />}
          label={`${label} · ${handle}`}
          checked={checked}
          disabled={blocked || full || (!checked && count >= botLimit)}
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
      {choices.length ? (
        <div
          className="
            flex max-h-1/2 flex-col gap-1 overflow-y-auto overscroll-contain
            *:shrink-0
          "
        >
          {choices}
        </div>
      ) : (
        <p>No other friends or bots are available.</p>
      )}
      <DialogDescription role="status">
        {room.direct && !separate
          ? "Private chat"
          : `${String(members.length)} of ${String(peopleLimit)} people`}{" "}
        · {count} of {botLimit} bots
        {separate ? (
          <span className="block">
            Separate group with the bot owner. No private messages will be
            copied.
          </span>
        ) : null}
      </DialogDescription>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      <DialogFooter>
        <DialogClose asChild>
          <Button variant="secondary">Cancel</Button>
        </DialogClose>
        {error ? (
          <Button disabled={blocked} variant="secondary" onClick={reload}>
            Reload choices
          </Button>
        ) : null}
        <Button
          ref={reviewButton}
          disabled={!changed || (separate ? busy : blocked)}
          onClick={() => {
            if (separate) void send();
            else {
              setReview(true);
              setError("");
            }
          }}
        >
          {separate ? "Start new chat" : "Review additions"}
        </Button>
      </DialogFooter>
    </>
  );
}

type Load =
  { status: "loading" | "failed" } | { status: "ready"; known: Seat[] };

export function ExpandPicker(props: Props) {
  const { local, api, blocked } = props;
  const [load, setLoad] = useState<Load | null>(null);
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
      open={load !== null}
      onOpenChange={(show) => {
        if (show) open();
        else setLoad(null);
      }}
    >
      <Tooltip label="Add people or bots" placement="below" align="end">
        {(trigger) => (
          <DialogTrigger asChild>
            <Button {...trigger} size="icon" variant="ghost" disabled={blocked}>
              <UserRoundPlus aria-hidden="true" className="size-5" />
            </Button>
          </DialogTrigger>
        )}
      </Tooltip>
      <DialogContent className="gap-3">
        <DialogHeader>
          <DialogTitle>Add people or bots</DialogTitle>
        </DialogHeader>
        {load?.status === "ready" ? (
          <Picker
            {...props}
            known={load.known}
            reload={open}
            close={() => {
              setLoad((pending) => (pending === load ? null : pending));
            }}
          />
        ) : load?.status === "failed" ? (
          <>
            <DialogDescription role="alert">
              Couldn’t load members and bots.
            </DialogDescription>
            <DialogFooter>
              <Button disabled={blocked} onClick={open}>
                Try again
              </Button>
            </DialogFooter>
          </>
        ) : (
          <DialogDescription role="status">
            Loading members and bots…
          </DialogDescription>
        )}
      </DialogContent>
    </Dialog>
  );
}
