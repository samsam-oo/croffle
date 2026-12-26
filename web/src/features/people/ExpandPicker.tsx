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
import { ProfileAvatar } from "./ProfileAvatar";
import {
  MAX_ROOM_BOTS,
  roomBots,
  type Grant,
  type Local,
  type PeopleApi,
  type Seat,
  type SocialAction,
} from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly local: Local;
  readonly bots: readonly Bot[];
  readonly busy: boolean;
}

interface Person {
  readonly id: string;
  readonly handle: string;
  readonly name: string;
  readonly avatar: string;
  readonly labels: ReadonlyMap<number, string>;
  readonly sharing: readonly Grant[];
}

function visible(name: string) {
  return reveal(name, true)
    .map((part) => (part.hidden ? part.code : part.text))
    .join("");
}

function options(
  me: string,
  bots: Props["bots"],
  contacts: PeopleApi["contacts"],
) {
  const people = new Map<string, Person>();
  people.set(me, {
    id: me,
    handle: "You",
    name: "You",
    avatar: "",
    labels: displayLabels(bots, (bot) => visible(bot.name)),
    sharing: [],
  });
  for (const friend of contacts) {
    if (friend.relation !== "friend") continue;
    people.set(friend.id, {
      id: friend.id,
      handle: `@${friend.username}`,
      name: visible(friend.name),
      avatar: friend.avatar,
      labels: displayLabels(friend.bots, (bot) => visible(bot.name)),
      sharing: friend.sharing,
    });
  }
  return people;
}

type Grants = Extract<SocialAction, { op: "expand" }>["grants"];

function selection(ids: readonly number[]) {
  return ids.length > 1
    ? { bot_id: null, bot_ids: ids }
    : { bot_id: ids[0] ?? null };
}

function separateGroup(
  others: readonly Seat[],
  own: readonly number[],
  grants: Grants,
): SocialAction {
  const first = grants[0];
  return {
    op: "chat",
    title: "",
    members: others.map(({ user, bot_ids }) => ({
      user,
      ...selection(bot_ids),
    })),
    ...selection(own),
    ...(first === undefined
      ? {}
      : own.length === 1
        ? { share: { users: first.users, rules: "" } }
        : { shares: grants.map((grant) => ({ ...grant, rules: "" })) }),
  };
}

function Review({
  action,
  people,
  members,
  grants,
  me,
  direct,
  busy,
  back,
  send,
}: {
  readonly action: SocialAction;
  readonly people: ReadonlyMap<string, Person>;
  readonly members: readonly Seat[];
  readonly grants: Grants;
  readonly me: string;
  readonly direct: boolean;
  readonly busy: boolean;
  readonly back: () => void;
  readonly send: () => void;
}) {
  const description = useId();
  const warning = useRef<HTMLParagraphElement>(null);
  useLayoutEffect(() => {
    warning.current?.focus();
  }, []);
  const separate = action.op === "chat";
  const sharing = grants.length > 0;
  return (
    <>
      <div
        id={description}
        className="flex flex-col gap-3 text-sm wrap-anywhere"
      >
        <p ref={warning} tabIndex={-1} className="font-medium">
          {separate
            ? "Start a separate shared group with the bot owner. No messages from this private chat will be copied."
            : direct
              ? "The full chat history stays here. New bots only see questions addressed to them. Their owner still can’t read this chat."
              : "New people and bots can see the full chat history. No other member needs to approve."}
        </p>
        <ul
          aria-label={separate ? "Separate group" : "After adding"}
          className="flex flex-col gap-1"
        >
          {members.map(({ user, bot_ids }) => {
            const person = people.get(user);
            return (
              <li key={user}>
                <span className="font-medium">
                  {direct && !separate && user !== me
                    ? "Bots shared by "
                    : null}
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
        {sharing ? (
          <div className="flex flex-col gap-1 border-t border-border pt-3">
            {grants.map(({ bot_id, users }) => (
              <p key={bot_id} className="font-medium">
                Share <bdi>{people.get(me)?.labels.get(bot_id)}</bdi> with{" "}
                {users.map((id) => people.get(id)?.handle).join(", ")}
              </p>
            ))}
            <p>
              These people, not their bots, can also ask in other chats until
              you stop sharing in Friends. Your bots use your AI account and may
              reveal private memory.
            </p>
          </div>
        ) : null}
      </div>
      <DialogFooter>
        <Button variant="secondary" disabled={busy} onClick={back}>
          Back
        </Button>
        <Button disabled={busy} aria-describedby={description} onClick={send}>
          {separate
            ? sharing
              ? "Share bots and start group"
              : "Start separate group"
            : direct
              ? "Add bots"
              : sharing
                ? "Share bots and add"
                : "Add and share history"}
        </Button>
      </DialogFooter>
    </>
  );
}

function Picker({
  api,
  local,
  bots,
  busy,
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
    () => options(me, bots, contacts),
    [me, bots, contacts],
  );
  const [people] = useState(current);
  const [members, setMembers] = useState(known);
  const [inviteOwner, setInviteOwner] = useState(false);
  const [review, setReview] = useState(false);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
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
  const changed =
    separate ||
    members.length !== known.length ||
    members.some(
      (seat, index) => seat.bot_ids.length !== known[index]?.bot_ids.length,
    );
  // An unrelated post must not interrupt consent. A different audience,
  // renumbered namesake or change in sharing must never inherit that consent.
  const stale =
    room.members.length !== known.length ||
    known.some(({ user, bot_ids }) => {
      const member = room.members.find(({ id }) => id === user);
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
        ) ||
        own.some((id) => {
          const oldGrant = before.sharing.find((g) => g.bot_id === id);
          const grant = now.sharing.find((g) => g.bot_id === id);
          return (
            oldGrant?.allow_bots !== grant?.allow_bots ||
            oldGrant?.rules !== grant?.rules
          );
        })
      );
    });
  if (stale && !saving)
    return (
      <>
        <p role="alert">
          The members or bot access changed. Reload before choosing again.
        </p>
        <DialogFooter>
          <Button disabled={busy} onClick={reload}>
            Reload choices
          </Button>
        </DialogFooter>
      </>
    );
  if (review) {
    const grants = own.flatMap((bot_id) => {
      const users = others
        .filter(
          ({ user }) =>
            !people.get(user)?.sharing.some((grant) => grant.bot_id === bot_id),
        )
        .map(({ user }) => user);
      return users.length ? [{ bot_id, users }] : [];
    });
    const action: SocialAction = separate
      ? separateGroup(others, own, grants)
      : {
          op: "expand",
          room: room.id,
          known,
          members,
          grants,
          history: true,
        };
    async function send() {
      setSaving(true);
      try {
        await api.social(action, setError);
        close();
      } catch {
        returning.current = true;
        setSaving(false);
        setReview(false);
      }
    }
    return (
      <Review
        action={action}
        people={people}
        members={members}
        grants={grants}
        me={me}
        direct={room.direct === true}
        busy={busy || saving}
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
    const full = !selected && others.length >= MAX_FRIENDS;
    const owner = user === directOwner;
    if (!initial || owner) {
      choices.push(
        <CheckboxRow
          key={user}
          media={<ProfileAvatar name={name} avatar={person.avatar} />}
          label={`${name} · ${handle}`}
          detail={owner ? "Include the owner in a separate group" : undefined}
          checked={owner ? separate : selected !== undefined}
          disabled={busy || full || (owner && required)}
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
          disabled={busy || full || (!checked && count >= MAX_ROOM_BOTS)}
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
      <p role="status" className="text-sm text-muted-foreground">
        {room.direct && !separate
          ? "Private chat"
          : `${String(members.length)} of ${String(MAX_FRIENDS + 1)} people`}{" "}
        · {count} of {MAX_ROOM_BOTS} bots
        {separate ? " · Separate group, without history" : null}
      </p>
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
          <Button disabled={busy} variant="secondary" onClick={reload}>
            Reload choices
          </Button>
        ) : null}
        <Button
          ref={reviewButton}
          disabled={busy || !changed}
          onClick={() => {
            setReview(true);
            setError("");
          }}
        >
          Review additions
        </Button>
      </DialogFooter>
    </>
  );
}

type Load =
  { status: "loading" | "failed" } | { status: "ready"; known: Seat[] };

export function ExpandPicker(props: Props) {
  const { local, api, busy } = props;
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
            <Button {...trigger} size="icon" variant="ghost" disabled={busy}>
              <UserRoundPlus aria-hidden="true" className="size-5" />
            </Button>
          </DialogTrigger>
        )}
      </Tooltip>
      <DialogContent className="gap-3">
        <DialogHeader>
          <DialogTitle>Add people or bots</DialogTitle>
          <DialogDescription>
            {local.room.direct
              ? "Only more bots from the same friend can join this private chat. Anyone else, including your own bots, needs a separate group with that friend."
              : "Choosing a friend’s bot includes its owner. Everyone must be friends and have access to each bot."}
          </DialogDescription>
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
            <p role="alert">Couldn’t load the current members and bots.</p>
            <DialogFooter>
              <Button disabled={busy} onClick={open}>
                Try again
              </Button>
            </DialogFooter>
          </>
        ) : (
          <p role="status">Loading members and bots…</p>
        )}
      </DialogContent>
    </Dialog>
  );
}
