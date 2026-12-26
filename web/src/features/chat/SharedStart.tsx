import { ChevronDown, Plus } from "lucide-react";
import { useId, useMemo, useState } from "react";

import {
  Button,
  cn,
  Input,
  SettingsSelect,
  Textarea,
  type SettingsSelectProps,
} from "../../ui";
import type { PeopleApi } from "../people/types";
import { PlainText } from "./PlainText";
import { MAX_FRIENDS, type FriendRecipient } from "./recipients";
import { byteLength } from "./text";

export interface ChatOptions {
  readonly title: string;
  readonly bot: number | null;
}

/** Only opens a conversation. There is no access to the private composer. */
export function SharedStart({
  people,
  selected,
  labels,
  online,
  privateDraft,
  suggestedBot,
  options,
  onChange,
  onStart,
}: {
  readonly people: PeopleApi;
  readonly selected: readonly FriendRecipient[];
  readonly labels: ReadonlyMap<number, string>;
  readonly online: boolean;
  readonly privateDraft: boolean;
  readonly suggestedBot: number | null;
  readonly options: ChatOptions;
  readonly onChange: (options: ChatOptions) => void;
  readonly onStart: () => void;
}) {
  const optionsId = useId();
  const disclosureId = useId();
  const errorId = useId();
  const { bot } = options;
  const title = options.title.trim();
  const tooLong = byteLength(title) > 120;
  const group = selected.length > 1;
  const [expanded, setExpanded] = useState(title !== "");
  const showOptions = group && (expanded || tooLong);
  const label = bot === null ? undefined : labels.get(bot);
  const unavailable = bot !== null && label === undefined;
  const suggestion =
    bot === null && suggestedBot !== null
      ? labels.get(suggestedBot)
      : undefined;
  const choices = useMemo(() => {
    const entries: SettingsSelectProps["options"][number][] = [
      {
        value: "",
        label: suggestion === undefined ? "No bot" : "Choose another",
      },
    ];
    for (const [value, name] of labels) {
      entries.push({ value, label: name });
    }
    if (unavailable) {
      entries.push({ value: bot, label: "Unavailable", disabled: true });
    }
    return entries;
  }, [labels, bot, suggestion, unavailable]);

  const access = selected.map(({ key, friend, bot: theirs }) => ({
    key,
    user: friend.id,
    allowsBots: theirs?.allow_bots,
    handle: `@${friend.username}`,
    grant:
      bot === null
        ? undefined
        : friend.sharing.find((grant) => grant.bot_id === bot),
  }));
  const audience = access.map(({ handle }) => handle).join(", ");
  const missing =
    label === undefined
      ? []
      : access.filter(({ grant }) => grant === undefined);
  const share = missing.length > 0;
  // A refresh can change a grant while the button has focus. Replace the
  // action as well as its draft, but keep both through unrelated polls.
  const [review, setReview] = useState({
    bot,
    label,
    access,
    rules: "",
    revision: 0,
  });
  if (
    review.bot !== bot ||
    review.label !== label ||
    review.access.length !== access.length ||
    access.some(({ key, handle, grant, allowsBots }, index) => {
      const previous = review.access[index];
      return (
        previous?.key !== key ||
        previous.handle !== handle ||
        previous.allowsBots !== allowsBots ||
        previous.grant?.allow_bots !== grant?.allow_bots ||
        previous.grant?.rules !== grant?.rules
      );
    })
  ) {
    setReview({ bot, label, access, rules: "", revision: review.revision + 1 });
  }
  const rulesLong = review.rules !== "" && byteLength(review.rules) > 4096;
  return (
    <div className="flex min-w-0 flex-col gap-2 px-1 py-2 text-sm">
      <div className="flex flex-col gap-1 wrap-anywhere text-muted-foreground">
        <p className="font-medium text-foreground">
          You and {audience} can see every message.
        </p>
        {group ? (
          <p>
            {selected.length + 1} of {MAX_FRIENDS + 1} people. Everyone must be
            friends with each other and have access to each bot.
          </p>
        ) : null}
        {privateDraft ? <p>Your unsent bot chat draft stays private.</p> : null}
      </div>
      {labels.size > 0 || unavailable ? (
        <div className="flex flex-wrap items-center justify-between gap-2">
          {suggestion !== undefined ? (
            <Button
              variant="secondary"
              className="max-w-full min-w-0"
              aria-label={`Bring ${suggestion} to chat`}
              disabled={people.busy}
              onClick={() => {
                onChange({ ...options, bot: suggestedBot });
              }}
            >
              <Plus aria-hidden="true" className="size-4 shrink-0" />
              <span className="truncate">
                Bring{" "}
                <bdi>
                  <PlainText text={suggestion} strict />
                </bdi>
              </span>
            </Button>
          ) : (
            <span className="font-medium">Bring a bot</span>
          )}
          {suggestion === undefined || labels.size > 1 ? (
            <SettingsSelect
              aria-label="Bring a bot"
              value={bot ?? ""}
              options={choices}
              disabled={people.busy}
              onValueChange={(value) => {
                onChange({
                  ...options,
                  bot: value === "" ? null : Number(value),
                });
              }}
            />
          ) : null}
        </div>
      ) : null}
      {showOptions ? (
        <div id={optionsId} className="flex flex-col gap-2 py-1">
          <label className="flex flex-col gap-1 font-medium">
            Group name (optional)
            <Input
              value={options.title}
              onChange={(event) => {
                onChange({ ...options, title: event.target.value });
              }}
              autoComplete="off"
              maxLength={120}
              disabled={people.busy}
              aria-invalid={tooLong}
            />
          </label>
          {tooLong ? (
            <p role="alert" className="text-destructive">
              Use at most 120 bytes for the group name.
            </p>
          ) : null}
        </div>
      ) : null}
      {unavailable ? (
        <p role="alert" className="text-destructive">
          Your bot is no longer available. Remove it or choose another bot.
        </p>
      ) : label !== undefined ? (
        <div
          key={review.revision}
          className="flex flex-col gap-2 wrap-anywhere"
        >
          {share ? (
            <>
              <p id={disclosureId}>
                Share{" "}
                <bdi>
                  <PlainText text={label} strict />
                </bdi>{" "}
                with {missing.map(({ handle }) => handle).join(", ")}, not their
                bots. They can ask it in other chats until you stop sharing in
                Friends. It can use your private memory and may reveal more than
                you intend.
              </p>
              <label className="flex flex-col gap-1 font-medium">
                Private instructions (optional)
                <Textarea
                  aria-label="Private instructions"
                  className="font-normal"
                  placeholder="What can your bot share with them?"
                  value={review.rules}
                  disabled={people.busy}
                  maxLength={4097}
                  autoComplete="off"
                  aria-invalid={rulesLong}
                  aria-describedby={rulesLong ? errorId : undefined}
                  onChange={(event) => {
                    setReview({ ...review, rules: event.target.value });
                  }}
                />
              </label>
              {rulesLong ? (
                <p id={errorId} role="alert" className="text-destructive">
                  Use at most 4,096 bytes for these instructions.
                </p>
              ) : null}
            </>
          ) : (
            <p className="text-muted-foreground">
              Everyone here can ask{" "}
              <bdi>
                <PlainText text={label} strict />
              </bdi>{" "}
              questions. It can use your private memory.
            </p>
          )}
          {access.some(({ allowsBots }) => allowsBots) ? (
            <p className="text-muted-foreground">
              You can give it a private brief in the chat. Everyone sees the
              question it sends.
            </p>
          ) : null}
        </div>
      ) : null}
      <div className="flex flex-wrap items-center justify-end gap-2">
        {group ? (
          <Button
            variant="ghost"
            size="sm"
            className="mr-auto px-1"
            aria-expanded={showOptions}
            aria-controls={showOptions ? optionsId : undefined}
            disabled={tooLong || people.busy}
            onClick={() => {
              setExpanded(!expanded);
            }}
          >
            Chat options
            <ChevronDown
              aria-hidden="true"
              className={cn("size-4", showOptions && "rotate-180")}
            />
          </Button>
        ) : null}
        <Button
          key={review.revision}
          disabled={
            !online || people.busy || unavailable || tooLong || rulesLong
          }
          aria-describedby={share ? disclosureId : undefined}
          onClick={() => {
            onStart();
            void people
              .social({
                op: "chat",
                members: selected.map(({ friend, bot }) => ({
                  user: friend.id,
                  bot_id: bot?.id ?? null,
                })),
                bot_id: bot,
                title,
                ...(share
                  ? {
                      share: {
                        users: missing.map(({ user }) => user),
                        rules: review.rules.trim() ? review.rules : "",
                      },
                    }
                  : {}),
              })
              .catch(() => {
                // The shell reports the failure. Keep the choices for retry.
              });
          }}
        >
          {share
            ? "Share and start chat"
            : group
              ? "Start group chat"
              : "Message"}
        </Button>
      </div>
    </div>
  );
}
