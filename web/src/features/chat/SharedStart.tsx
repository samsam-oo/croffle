import { ChevronDown } from "lucide-react";
import { useId, useState } from "react";

import { Button, cn, Input, SettingsSelect } from "../../ui";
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
  options,
  onChange,
  onStart,
}: {
  readonly people: PeopleApi;
  readonly selected: readonly FriendRecipient[];
  readonly labels: ReadonlyMap<number, string>;
  readonly online: boolean;
  readonly privateDraft: boolean;
  readonly options: ChatOptions;
  readonly onChange: (options: ChatOptions) => void;
  readonly onStart: () => void;
}) {
  const optionsId = useId();
  const { bot } = options;
  const title = options.title.trim();
  const tooLong = byteLength(title) > 120;
  const group = selected.length > 1;
  const [expanded, setExpanded] = useState(bot !== null || title !== "");
  const available = [];
  for (const [id, label] of labels) {
    if (
      selected.every(({ friend }) =>
        friend.sharing.some((grant) => grant.bot_id === id),
      )
    ) {
      available.push({ value: id, label });
    }
  }
  const missing = bot !== null && !available.some(({ value }) => value === bot);
  if (missing) {
    available.push({ value: bot, label: "Unavailable", disabled: true });
  }
  const hasOptions = group || available.length > 0;
  const showOptions = hasOptions && (expanded || missing || tooLong);
  const audience = selected
    .map(({ friend }) => `@${friend.username}`)
    .join(", ");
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
      {showOptions ? (
        <div id={optionsId} className="flex flex-col gap-2 py-1">
          {group ? (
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
          ) : null}
          {tooLong ? (
            <p role="alert" className="text-destructive">
              Use at most 120 bytes for the group name.
            </p>
          ) : null}
          {available.length > 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-medium">Bring a bot</span>
              <SettingsSelect
                aria-label="Bring a bot"
                value={bot ?? ""}
                options={[{ value: "", label: "No bot" }, ...available]}
                disabled={people.busy}
                onValueChange={(value) => {
                  onChange({
                    ...options,
                    bot: value === "" ? null : Number(value),
                  });
                }}
              />
            </div>
          ) : labels.size > 0 ? (
            <p className="text-muted-foreground">
              To bring your bot, share it with everyone here in Friends.
            </p>
          ) : null}
        </div>
      ) : null}
      {missing ? (
        <p role="alert" className="text-destructive">
          Your bot is no longer available to everyone. Choose another option.
        </p>
      ) : bot !== null ? (
        <p className="wrap-anywhere text-muted-foreground">
          Everyone here can ask{" "}
          <bdi>
            <PlainText text={labels.get(bot) ?? "your bot"} strict />
          </bdi>{" "}
          questions.
          {selected.some(({ bot }) => bot?.allow_bots)
            ? " You can give it a private brief in the chat. Everyone sees the question it sends."
            : null}
        </p>
      ) : null}
      <div className="flex flex-wrap items-center justify-end gap-2">
        {hasOptions ? (
          <Button
            variant="ghost"
            size="sm"
            className="mr-auto px-1"
            aria-expanded={showOptions}
            aria-controls={showOptions ? optionsId : undefined}
            disabled={missing || tooLong || people.busy}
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
          disabled={!online || people.busy || missing || tooLong}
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
              })
              .catch(() => {
                // The shell reports the failure. Keep the choices for retry.
              });
          }}
        >
          {group ? "Start group chat" : "Message"}
        </Button>
      </div>
    </div>
  );
}
