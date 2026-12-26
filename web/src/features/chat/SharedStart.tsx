import { ChevronDown, Plus } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";

import { Button, cn, Input, Textarea } from "../../ui";
import type { Grant, PeopleApi, SocialAction } from "../people/types";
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

/** Only opens a conversation. There is no access to the private composer. */
export function SharedStart({
  people,
  selected,
  bots,
  labels,
  online,
  privateDraft,
  suggestedBot,
  onBring,
  name,
  onName,
}: {
  readonly people: PeopleApi;
  readonly selected: readonly FriendRecipient[];
  readonly bots: Recipients;
  readonly labels: ReadonlyMap<number, string>;
  readonly online: boolean;
  readonly privateDraft: boolean;
  readonly suggestedBot: number | null;
  readonly onBring: (id: number) => void;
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
  const suggestion =
    suggestedBot === null ? undefined : labels.get(suggestedBot);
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
  const [review, setReview] = useState({
    selected,
    access,
    title: null as string | null,
    revision: 0,
  });
  if (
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
    setReview({ selected, access, title: null, revision: review.revision + 1 });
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
      .social({
        op: "chat",
        members: friends.map(({ friend }) => ({
          user: friend.id,
          ...botSelection(
            selected.flatMap(({ bot, friend: owner }) =>
              bot !== null && owner.id === friend.id ? [bot.id] : [],
            ),
          ),
        })),
        ...botSelection(bots),
        title,
        ...(first === undefined
          ? {}
          : bots.length === 1
            ? { share: { users: first.users, rules: first.rules } }
            : { shares }),
      })
      .catch(() => {
        // The shell reports the refusal. Never retry a stale grant directly.
        if (first !== undefined) {
          setReview((current) =>
            current === review ? { ...current, title: null } : current,
          );
        }
      });
  }

  return (
    <div
      className="
        flex min-w-0 shrink-0 flex-col gap-2 border-t border-border px-1 py-2
        text-sm
      "
    >
      {share && review.title !== null ? (
        <SharingReview
          additions={additions}
          disabled={disabled}
          onBack={() => {
            returning.current = true;
            setReview({ ...review, title: null });
          }}
          onShare={start}
        />
      ) : (
        <>
          {privateDraft ? (
            <p className="text-xs text-muted-foreground">
              Your unsent bot chat draft stays private.
            </p>
          ) : null}
          {unavailable ? (
            <p role="alert" className="text-destructive">
              A bot is no longer available. Remove it to continue.
            </p>
          ) : bots.length > 0 && !share ? (
            <p className="text-xs text-muted-foreground">
              Everyone here can ask your selected bots. They can use your
              private memory.
            </p>
          ) : null}
          {group ? (
            <Input
              compact
              aria-label="Group name (optional)"
              placeholder="Group name (optional)"
              value={name}
              onChange={(event) => {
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
          <div className="flex items-center justify-end gap-2">
            {suggestion !== undefined && suggestedBot !== null ? (
              <Button
                variant="ghost"
                className="mr-auto min-w-0 shrink px-1"
                disabled={people.busy}
                onClick={() => {
                  onBring(suggestedBot);
                }}
              >
                <Plus aria-hidden="true" className="size-4 shrink-0" />
                <span className="truncate">
                  Bring{" "}
                  <bdi>
                    <PlainText text={suggestion} strict />
                  </bdi>{" "}
                  to chat
                </span>
              </Button>
            ) : share ? (
              <span className="mr-auto text-xs text-muted-foreground">
                Review sharing
              </span>
            ) : null}
            <Button
              key={review.revision}
              ref={continueButton}
              disabled={disabled}
              onClick={() => {
                if (share) setReview({ ...review, title });
                else start();
              }}
            >
              {share ? "Continue" : group ? "Start group chat" : "Message"}
            </Button>
          </div>
        </>
      )}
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
  onBack,
  onShare,
}: {
  readonly additions: readonly Addition[];
  readonly disabled: boolean;
  readonly onBack: () => void;
  readonly onShare: (shares: Shares) => void;
}) {
  const disclosureId = useId();
  const disclosure = useRef<HTMLParagraphElement>(null);
  const [rules, setRules] = useState<Readonly<Record<number, Instructions>>>(
    {},
  );
  useLayoutEffect(() => {
    disclosure.current?.focus();
  }, []);

  return (
    <>
      <p id={disclosureId} ref={disclosure} tabIndex={-1}>
        These people, not their bots, can ask in other chats until you stop
        sharing in Friends. Bots can use your private memory and may reveal more
        than you intend.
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
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button
          variant="ghost"
          className="mr-auto px-2"
          disabled={disabled}
          onClick={onBack}
        >
          Back
        </Button>
        <Button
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
          placeholder="What can your bot share with them?"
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
