import { ChevronDown } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { Button, cn, Input, Textarea } from "../../ui";
import { openThread } from "../people/People";
import { suggestChat, type ChatSuggestion } from "../people/api";
import type { Grant, PeopleApi, SocialAction } from "../people/types";
import { ExistingChat } from "./ExistingChat";
import { PlainText } from "./PlainText";
import type { FriendRecipient, Recipients } from "./recipients";
import { byteLength } from "./text";

interface Access {
  readonly id: number;
  readonly label: string | undefined;
  readonly grants: readonly (Grant | undefined)[];
}

interface Addition {
  readonly id: number;
  readonly label: string;
  readonly users: readonly string[];
  readonly handles: string;
}

type Shares = NonNullable<Extract<SocialAction, { op: "chat" }>["shares"]>;

function botSelection(ids: Recipients) {
  return ids.length > 1
    ? { bot_id: null, bot_ids: ids }
    : { bot_id: ids[0] ?? null };
}

function friendBots(selected: readonly FriendRecipient[], user: string) {
  return selected.flatMap(({ bot, friend }) =>
    bot !== null && friend.id === user ? [bot.id] : [],
  );
}

/** Remount on a roster or permission change, not on unrelated directory polls. */
function SharedSuggestion({
  engineKey,
  me,
  selected,
  access,
  disabled,
}: {
  readonly engineKey: string;
  readonly me: string;
  readonly selected: readonly FriendRecipient[];
  readonly access: readonly Access[];
  readonly disabled: boolean;
}) {
  const [room, setRoom] = useState<ChatSuggestion | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    const members = [
      { user: me, bot_ids: access.map(({ id }) => id) },
      ...selected
        .filter(({ bot }) => bot === null)
        .map(({ friend }) => ({
          user: friend.id,
          bot_ids: friendBots(selected, friend.id),
        })),
    ];
    void suggestChat(engineKey, members, controller.signal)
      .then((match) => {
        if (!controller.signal.aborted) setRoom(match);
      })
      .catch(() => {
        // An unavailable suggestion never blocks starting a new chat.
        if (!controller.signal.aborted) setRoom(null);
      });
    return () => {
      controller.abort();
    };
  }, [engineKey, me, selected, access]);

  return room === null ? null : (
    <ExistingChat
      title={room.title}
      disabled={disabled}
      onOpen={() => {
        openThread(room.id);
      }}
    />
  );
}

/** Only opens a conversation. There is no access to the private composer. */
export function SharedStart({
  engineKey,
  people,
  selected,
  bots,
  labels,
  online,
  privateDraft,
  onBack,
  onReviewChange,
  name,
  onName,
}: {
  readonly engineKey: string;
  readonly people: PeopleApi;
  readonly selected: readonly FriendRecipient[];
  readonly bots: Recipients;
  readonly labels: ReadonlyMap<number, string>;
  readonly online: boolean;
  readonly privateDraft: boolean;
  readonly onBack: (() => void) | undefined;
  readonly onReviewChange: (reviewing: boolean) => void;
  readonly name: string;
  readonly onName: (name: string) => void;
}) {
  const titleError = useId();
  const continueButton = useRef<HTMLButtonElement>(null);
  const returning = useRef(false);
  const friends = selected.filter(({ bot }) => bot === null);
  const group = friends.length > 1;
  const title = group ? name.trim() : "";
  const tooLong = title !== "" && byteLength(title) > 120;
  const [error, setError] = useState("");
  const access: Access[] = bots.map((id) => ({
    id,
    label: labels.get(id),
    grants: friends.map(({ friend }) =>
      friend.sharing.find((grant) => grant.bot_id === id),
    ),
  }));
  const unavailable = access.some(({ label }) => label === undefined);
  const disabled = !online || people.busy || unavailable || tooLong;
  const additions: Addition[] = [];
  for (const { id, label, grants } of access) {
    if (label === undefined) continue;
    const missing = friends.filter((_, index) => grants[index] === undefined);
    if (missing.length > 0) {
      additions.push({
        id,
        label,
        users: missing.map(({ friend }) => friend.id),
        handles: missing.map(({ friend }) => `@${friend.username}`).join(", "),
      });
    }
  }
  const share = additions.length > 0;

  // Replace even a focused action on a permission change. Unrelated polls
  // must not interrupt the review or discard private instructions.
  const me = people.accounts.me.id;
  const [review, setReview] = useState({
    engineKey,
    me,
    selected,
    access,
    title: null as string | null,
    revision: 0,
  });
  if (
    review.engineKey !== engineKey ||
    review.me !== me ||
    (review.title !== null && (review.title !== title || !online)) ||
    review.selected.length !== selected.length ||
    selected.some(({ key, friend, label, bot }, index) => {
      const previous = review.selected[index];
      return (
        previous?.key !== key ||
        previous.friend.username !== friend.username ||
        previous.label !== label ||
        previous.bot?.allow_bots !== bot?.allow_bots
      );
    }) ||
    review.access.length !== access.length ||
    access.some(({ id, label, grants }, index) => {
      const previous = review.access[index];
      return (
        previous?.id !== id ||
        previous.label !== label ||
        grants.some(
          (grant, i) =>
            previous.grants[i]?.allow_bots !== grant?.allow_bots ||
            previous.grants[i]?.rules !== grant?.rules,
        )
      );
    })
  ) {
    setReview({
      engineKey,
      me,
      selected,
      access,
      title: null,
      revision: review.revision + 1,
    });
    setError("");
  }

  useLayoutEffect(() => {
    if (returning.current) {
      returning.current = false;
      continueButton.current?.focus();
    }
  }, [review.title]);

  function start(shares: Shares = []) {
    const first = shares[0];
    void people
      .social(
        {
          op: "chat",
          fresh: true,
          members: friends.map(({ friend }) => ({
            user: friend.id,
            ...botSelection(friendBots(selected, friend.id)),
          })),
          ...botSelection(bots),
          title,
          ...(first === undefined
            ? {}
            : bots.length === 1
              ? { share: { users: first.users, rules: first.rules } }
              : { shares }),
        },
        setError,
      )
      .catch(() => {
        setError((message) => message || "Couldn’t start the chat.");
        // Never retry a stale grant directly.
        if (first !== undefined) {
          setReview((current) =>
            current === review ? { ...current, title: null } : current,
          );
        }
      });
  }

  if (share && review.title !== null) {
    return (
      <SharingReview
        additions={additions}
        disabled={disabled}
        onReviewChange={onReviewChange}
        onBack={() => {
          returning.current = true;
          setReview({ ...review, title: null });
        }}
        onShare={start}
      />
    );
  }

  return (
    <div
      className="
        flex min-w-0 shrink-0 flex-col gap-2 border-t border-border px-4 py-3
        text-sm
        phone-stage:py-1
        recipient-short:gap-1 recipient-short:py-1
      "
    >
      {group ? (
        <Input
          compact
          aria-label="Group name (optional)"
          placeholder="Group name (optional)"
          value={name}
          onChange={(event) => {
            setError("");
            onName(event.target.value);
          }}
          autoComplete="off"
          maxLength={120}
          disabled={people.busy}
          aria-invalid={tooLong}
          aria-describedby={tooLong ? titleError : undefined}
        />
      ) : null}
      {tooLong ? (
        <p id={titleError} role="alert" className="text-destructive">
          Use at most 120 bytes for the group name.
        </p>
      ) : null}
      {unavailable ? (
        <p role="alert" className="text-destructive">
          A bot is no longer available. Remove it to continue.
        </p>
      ) : error ? (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      ) : privateDraft && !tooLong ? (
        <p className="text-xs text-muted-foreground">
          Your draft stays private.
        </p>
      ) : null}
      {online && !unavailable && !share ? (
        <SharedSuggestion
          key={review.revision}
          engineKey={engineKey}
          me={me}
          selected={review.selected}
          access={review.access}
          disabled={people.busy}
        />
      ) : null}
      <div className={cn("grid gap-2", onBack && "grid-cols-2")}>
        {onBack ? (
          <Button
            variant="secondary"
            disabled={online && people.busy}
            onClick={onBack}
          >
            Cancel
          </Button>
        ) : null}
        <Button
          key={review.revision}
          ref={continueButton}
          className="min-w-0 px-2 whitespace-normal"
          disabled={disabled}
          onClick={() => {
            setError("");
            if (share) setReview({ ...review, title });
            else start();
          }}
        >
          {share ? "Review sharing" : "Start new chat"}
        </Button>
      </div>
    </div>
  );
}

interface Instructions {
  readonly value: string;
  readonly tooLong: boolean;
}

function SharingReview({
  additions,
  disabled,
  onReviewChange,
  onBack,
  onShare,
}: {
  readonly additions: readonly Addition[];
  readonly disabled: boolean;
  readonly onReviewChange: (reviewing: boolean) => void;
  readonly onBack: () => void;
  readonly onShare: (shares: Shares) => void;
}) {
  const disclosureId = useId();
  const disclosure = useRef<HTMLParagraphElement>(null);
  const [rules, setRules] = useState<Readonly<Record<number, Instructions>>>(
    {},
  );
  useLayoutEffect(() => {
    onReviewChange(true);
    disclosure.current?.focus();
    return () => {
      onReviewChange(false);
    };
  }, [onReviewChange]);

  return (
    <>
      <div
        className="
          min-h-0 min-w-0 space-y-2 overflow-y-auto overscroll-contain px-4 py-2
          text-sm
        "
      >
        <p id={disclosureId} ref={disclosure} tabIndex={-1}>
          These people, not their bots, can ask across chats until you stop
          sharing in Friends. Replies may reveal private memory.
        </p>
        {additions.map(({ id, label, handles }) => (
          <BotSharing
            key={id}
            disclosureId={`${disclosureId}-${String(id)}`}
            label={label}
            handles={handles}
            multiple={additions.length > 1}
            disabled={disabled}
            rules={rules[id]}
            onChange={(value) => {
              setRules({
                ...rules,
                [id]: { value, tooLong: byteLength(value) > 4096 },
              });
            }}
          />
        ))}
      </div>
      <div
        className="
          grid shrink-0 grid-cols-2 gap-2 border-t border-border px-4 py-3
          phone-stage:py-1
        "
      >
        <Button variant="secondary" disabled={disabled} onClick={onBack}>
          Back
        </Button>
        <Button
          className="min-w-0 px-2 whitespace-normal"
          disabled={disabled || additions.some(({ id }) => rules[id]?.tooLong)}
          aria-describedby={[
            disclosureId,
            ...additions.map(({ id }) => `${disclosureId}-${String(id)}`),
          ].join(" ")}
          onClick={() => {
            onShare(
              additions.map(({ id, users }) => {
                const text = rules[id]?.value ?? "";
                return { bot_id: id, users, rules: text.trim() ? text : "" };
              }),
            );
          }}
        >
          Share and start chat
        </Button>
      </div>
    </>
  );
}

function BotSharing({
  disclosureId,
  label,
  handles,
  multiple,
  disabled,
  rules,
  onChange,
}: {
  readonly disclosureId: string;
  readonly label: string;
  readonly handles: string;
  readonly multiple: boolean;
  readonly disabled: boolean;
  readonly rules: Instructions | undefined;
  readonly onChange: (value: string) => void;
}) {
  const instructionsId = useId();
  const errorId = useId();
  const [expanded, setExpanded] = useState(false);
  const name = multiple
    ? `Private instructions for ${label}`
    : "Private instructions";
  return (
    <div
      role="group"
      aria-labelledby={disclosureId}
      className="flex min-w-0 flex-col gap-1 border-t border-border pt-2"
    >
      <p id={disclosureId} className="wrap-anywhere">
        Share{" "}
        <bdi className="font-medium">
          <PlainText text={label} strict />
        </bdi>{" "}
        with <span className="font-medium">{handles}</span>
      </p>
      <Button
        size="sm"
        variant="ghost"
        className="self-start px-1"
        aria-expanded={expanded}
        aria-controls={expanded ? instructionsId : undefined}
        disabled={disabled || rules?.tooLong}
        onClick={() => {
          setExpanded(!expanded);
        }}
      >
        Private instructions{" "}
        {multiple ? (
          <span className="sr-only">
            {" "}
            for <PlainText text={label} strict />
          </span>
        ) : null}
        {!expanded && rules?.value.trim() ? " (added)" : null}
        <ChevronDown
          aria-hidden="true"
          className={cn("size-4", expanded && "rotate-180")}
        />
      </Button>
      {expanded ? (
        <Textarea
          id={instructionsId}
          aria-label={name}
          value={rules?.value ?? ""}
          disabled={disabled}
          maxLength={4097}
          autoComplete="off"
          aria-invalid={rules?.tooLong}
          aria-describedby={rules?.tooLong ? errorId : disclosureId}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      ) : null}
      {rules?.tooLong ? (
        <p id={errorId} role="alert" className="text-destructive">
          Use at most 4,096 bytes for these instructions.
        </p>
      ) : null}
    </div>
  );
}
