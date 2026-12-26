import { useState } from "react";

import { Button, Input, SettingsSelect } from "../../ui";
import type { PeopleApi } from "../people/types";
import { PlainText } from "./PlainText";
import type { FriendRecipient } from "./recipients";
import { byteLength } from "./text";

/** Opens a room, not a message. A new audience starts with no sending bot. */
export function SharedStart({
  people,
  selected,
  labels,
  online,
  privateDraft,
}: {
  readonly people: PeopleApi;
  readonly selected: readonly FriendRecipient[];
  readonly labels: ReadonlyMap<number, string>;
  readonly online: boolean;
  readonly privateDraft: boolean;
}) {
  const [name, setName] = useState("");
  const [bot, setBot] = useState<number | null>(null);
  const title = name.trim();
  const tooLong = byteLength(title) > 120;
  const group = selected.length > 1;
  const options = [];
  for (const [id, label] of labels) {
    if (
      selected.every(({ friend }) =>
        friend.sharing.some((grant) => grant.bot_id === id),
      )
    ) {
      options.push({ value: id, label });
    }
  }
  const missing = bot !== null && !options.some(({ value }) => value === bot);
  if (missing) {
    options.push({ value: bot, label: "Unavailable", disabled: true });
  }
  const disabled = !online || people.busy || missing || tooLong;

  return (
    <form
      className="flex flex-col items-start gap-3 rounded-2xl bg-surface p-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (disabled) return;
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
            // The shell reports the failure. Leave these choices for retry.
          });
      }}
    >
      <div className="flex flex-col gap-1 text-sm wrap-anywhere">
        <p className="font-medium">Every message is visible to you and:</p>
        <ul className="flex flex-col gap-1">
          {selected.map(({ key, friend, bot, label }) => (
            <li key={key}>
              @{friend.username}
              {bot === null ? null : (
                <>
                  {" — bot "}
                  <bdi>
                    <PlainText text={label} strict />
                  </bdi>
                  <span className="text-muted-foreground">
                    {bot.allow_bots
                      ? " · Other bots can ask"
                      : " · Only people can ask"}
                  </span>
                </>
              )}
            </li>
          ))}
        </ul>
      </div>
      {group ? (
        <>
          <p className="text-sm text-muted-foreground">
            Everyone must be friends with each other. Each bot must be shared
            with everyone here.
          </p>
          <label className="flex w-full flex-col gap-1 text-sm font-medium">
            Group name (optional)
            <Input
              value={name}
              onChange={(event) => {
                setName(event.target.value);
              }}
              autoComplete="off"
              maxLength={120}
              disabled={people.busy}
              aria-invalid={tooLong}
            />
          </label>
          {tooLong ? (
            <p role="alert" className="text-sm text-destructive">
              Use at most 120 bytes for the group name.
            </p>
          ) : null}
        </>
      ) : null}
      {options.length > 0 ? (
        <div className="flex w-full flex-wrap items-center gap-2 text-sm">
          <span className="font-medium">Bring a bot</span>
          <SettingsSelect
            aria-label="Bring a bot"
            value={bot ?? ""}
            options={[{ value: "", label: "No bot" }, ...options]}
            disabled={people.busy}
            onValueChange={(value) => {
              setBot(value === "" ? null : Number(value));
            }}
          />
        </div>
      ) : labels.size > 0 ? (
        <p className="text-sm text-muted-foreground">
          To bring your bot, share it with everyone here in People.
        </p>
      ) : null}
      {missing ? (
        <p role="alert" className="text-sm text-destructive">
          Your bot is no longer available to everyone. Choose another option.
        </p>
      ) : bot !== null ? (
        <p className="text-sm text-muted-foreground">
          Everyone here can ask your bot questions.
          {selected.some(({ bot }) => bot?.allow_bots)
            ? " You can give it a private brief in the chat. Everyone sees the question it sends."
            : null}
        </p>
      ) : null}
      {privateDraft ? (
        <p className="text-sm text-muted-foreground">
          Your unsent bot chat draft stays private.
        </p>
      ) : null}
      <Button type="submit" disabled={disabled}>
        Start chat
      </Button>
    </form>
  );
}
