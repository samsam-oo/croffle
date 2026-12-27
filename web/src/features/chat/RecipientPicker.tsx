import { XIcon } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";

import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ChatRoom, ChatTree, Engine } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { ProfileAvatar } from "../people/ProfileAvatar";
import { MAX_ROOM_BOTS, type PeopleApi } from "../people/types";
import { archiveIndex, isUnusedPrimary } from "../roster/explorer";
import { navigate } from "../shell/navigation";
import { Button, cn } from "../../ui";
import { ExistingChat } from "./ExistingChat";
import { PickerChoice, PickerFrame, usePickerSearch } from "./Picker";
import { searchRecipients } from "./recipientSearch";
import {
  friendRecipients,
  MAX_FRIENDS,
  toggleFriend,
  type FriendPick,
  type FriendRecipient,
  type Recipients,
  type Selection,
} from "./recipients";
import { SharedStart } from "./SharedStart";

const SEARCH = "Search friends and bots";

/** The lead answers by default. The order of the other bots doesn't matter. */
function latestPrivateChat(
  tree: ChatTree,
  bots: readonly Bot[],
  to: Recipients,
): ChatRoom | undefined {
  const { hiddenChat } = archiveIndex(tree.folders);
  const group = to.length > 1 ? new Set(to) : null;
  let latest: ChatRoom | undefined;
  for (const chat of tree.chats) {
    if (
      chat.botId !== to[0] ||
      chat.members.length !== (group?.size ?? 0) ||
      hiddenChat(chat) ||
      isUnusedPrimary(chat, bots) ||
      (group !== null && !chat.members.every((id) => group.has(id)))
    ) {
      continue;
    }
    if (
      latest === undefined ||
      chat.activity > latest.activity ||
      (chat.activity === latest.activity && chat.id > latest.id)
    ) {
      latest = chat;
    }
  }
  return latest;
}

function Unavailable({
  disabled,
  onRemove,
}: {
  readonly disabled: boolean;
  readonly onRemove: () => void;
}) {
  return (
    <Button
      variant="ghost"
      className="w-full justify-between"
      disabled={disabled}
      onClick={onRemove}
    >
      <span className="sr-only">Remove</span> Unavailable{" "}
      <span className="sr-only">from recipients</span>
      <XIcon aria-hidden="true" className="size-4" />
    </Button>
  );
}

/** Only explicit choices can follow a friend into a shared chat. Resolve all
 * names and grants against live contacts; revoked choices stay removable. */
export function RecipientPicker({
  navigation,
  engine,
  labels,
  people,
  initial,
  privateDraft,
  wide,
  onBack,
  onChoose,
}: {
  readonly navigation?: ReactNode;
  readonly engine: Engine;
  readonly labels: ReadonlyMap<number, string>;
  readonly people: PeopleApi | null;
  readonly initial: Recipients;
  readonly privateDraft: boolean;
  readonly wide: boolean;
  readonly onBack: (() => void) | undefined;
  readonly onChoose: (to: Recipients) => void;
}) {
  const { bots, tree } = engine;
  const contacts = people?.contacts;
  const friends = useMemo(() => friendRecipients(contacts ?? []), [contacts]);
  const [inherited, setInherited] = useState(initial);
  const [picked, setPicked] = useState<Recipients>([]);
  const [picks, setPicks] = useState<readonly FriendPick[]>([]);
  const [title, setTitle] = useState("");
  const [reviewing, setReviewing] = useState(false);
  const selected = useMemo(
    () =>
      picks.map<Selection>(
        ({ key }) =>
          friends.find((choice) => choice.key === key) ?? { key, friend: null },
      ),
    [picks, friends],
  );
  const shared = picks.length > 0;
  const disabled = engine.status === "online" && people?.busy === true;
  const friendCount = picks.filter(({ key, owner }) => key === owner).length;
  const to = useMemo(() => {
    if (inherited.length === 0) return picked;
    if (picked.length === 0) return inherited;
    return [...inherited, ...picked];
  }, [inherited, picked]);
  const botCount = to.length + picks.length - friendCount;
  const atLimit = friendCount >= MAX_FRIENDS;
  const botLimit = shared ? MAX_ROOM_BOTS : MAX_MEMBERS;
  const unavailable = to.filter((id) => !labels.has(id));
  const existing = useMemo(
    () =>
      !shared && tree && to.length > 0 && unavailable.length === 0
        ? latestPrivateChat(tree, bots, to)
        : undefined,
    [shared, tree, bots, to, unavailable.length],
  );
  const filter = usePickerSearch(wide, picks.length + to.length);
  const { query, selectedOnly, continueSearch } = filter;
  const {
    people: persons,
    mine,
    received,
  } = useMemo(() => {
    if (!selectedOnly) return searchRecipients(query, friends, bots, labels);
    const mine: Bot[] = [];
    for (const id of to) {
      const bot = bots.find((item) => item.id === id);
      if (bot) mine.push(bot);
    }
    return searchRecipients(
      "",
      selected.filter(
        (choice): choice is FriendRecipient => choice.friend !== null,
      ),
      mine,
      labels,
    );
  }, [selectedOnly, query, friends, bots, labels, selected, to]);
  const select = (pick: FriendPick) => {
    if (inherited.length > 0) setInherited([]);
    const next = toggleFriend(picks, pick);
    setPicks(next);
    if (next.filter(({ key, owner }) => key === owner).length < 2) setTitle("");
    continueSearch();
  };
  const removeBot = (id: number) => {
    if (inherited.includes(id)) {
      setInherited(inherited.filter((bot) => bot !== id));
    } else {
      setPicked(picked.filter((bot) => bot !== id));
    }
    continueSearch();
  };
  const addressKey = (key: "Backspace" | "Enter") => {
    if (key === "Enter") {
      // Never skip a disabled first match to pick a different audience.
      filter.list.current
        ?.querySelector<HTMLButtonElement>("ul button")
        ?.click();
      return;
    }
    const bot = to.at(-1);
    const pick = picks.at(-1);
    if (bot !== undefined) removeBot(bot);
    else if (pick) select(pick);
  };

  const choices = (title: string, rows: readonly FriendRecipient[]) =>
    rows.length === 0 ? null : (
      <ul aria-label={title}>
        {rows.map(({ friend, bot, key, label }) => {
          const checked = picks.some((pick) => pick.key === key);
          const needsOwner = !picks.some((pick) => pick.key === friend.id);
          const removesBots =
            checked &&
            picks.some(
              (pick) => pick.owner === friend.id && pick.key !== pick.owner,
            );
          return (
            <PickerChoice
              key={key}
              label={label}
              avatar={
                bot === null ? (
                  <ProfileAvatar name={friend.name} avatar={friend.avatar} />
                ) : (
                  <BotAvatar name={bot.name} />
                )
              }
              owner={
                bot === null
                  ? `@${friend.username}`
                  : `bot of @${friend.username}`
              }
              note={
                bot === null
                  ? removesBots
                    ? "Removes their bots too"
                    : undefined
                  : bot.allow_bots
                    ? "Bots can ask"
                    : "Only people can ask"
              }
              checked={checked}
              disabled={
                disabled ||
                (atLimit && needsOwner) ||
                (!checked &&
                  bot !== null &&
                  botCount - inherited.length >= MAX_ROOM_BOTS)
              }
              onSelect={() => {
                select({ key, owner: friend.id });
              }}
            />
          );
        })}
      </ul>
    );

  const count = (
    <span role="status">
      {friendCount + 1}/{MAX_FRIENDS + 1} people · {botCount}/{botLimit} bots
    </span>
  );
  const rowCount = friends.length + bots.length;
  return (
    <PickerFrame
      title="New chat"
      count={count}
      group="Recipients"
      navigation={navigation}
      wide={wide}
      disabled={disabled}
      reviewing={reviewing}
      rowCount={rowCount}
      searchLabel={SEARCH}
      filter={filter}
      onAddressKey={addressKey}
      onBack={onBack}
      rows={
        reviewing ? null : (
          <>
            {query === "" ? (
              <>
                {selected.map((choice, index) =>
                  choice.friend === null ? (
                    <Unavailable
                      key={choice.key}
                      disabled={disabled}
                      onRemove={() => {
                        const pick = picks[index];
                        if (pick) select(pick);
                      }}
                    />
                  ) : null,
                )}
                {unavailable.map((id) => (
                  <Unavailable
                    key={id}
                    disabled={disabled}
                    onRemove={() => {
                      removeBot(id);
                    }}
                  />
                ))}
              </>
            ) : null}
            {!selectedOnly &&
            mine.length === 0 &&
            persons.length === 0 &&
            received.length === 0 ? (
              <p
                role="status"
                className="
                  px-2 py-4 text-center text-base text-muted-foreground
                "
              >
                {rowCount === 0
                  ? "No friends or bots yet"
                  : "No matching friends or bots"}
              </p>
            ) : null}
            {choices("Friends", persons)}
            {mine.length > 0 ? (
              <ul aria-label="My bots">
                {mine.map(({ id, name }) => {
                  const checked = to.includes(id);
                  const lead = !shared && to.length > 1 && id === to[0];
                  const fromDraft =
                    friends.length > 0 && inherited.includes(id);
                  return (
                    <PickerChoice
                      key={id}
                      label={labels.get(id) ?? name}
                      avatar={<BotAvatar name={name} />}
                      note={
                        lead && fromDraft ? (
                          <>
                            <span>Lead</span> · <span>Private draft only</span>
                          </>
                        ) : fromDraft ? (
                          "Private draft only"
                        ) : lead ? (
                          "Lead"
                        ) : undefined
                      }
                      checked={checked}
                      disabled={disabled || (!checked && botCount >= botLimit)}
                      onSelect={() => {
                        if (checked) removeBot(id);
                        else {
                          setPicked([...picked, id]);
                          continueSearch();
                        }
                      }}
                    />
                  );
                })}
              </ul>
            ) : null}
            {choices("Shared bots", received)}
          </>
        )
      }
    >
      {shared &&
      botCount <= MAX_ROOM_BOTS &&
      people !== null &&
      selected.every(
        (choice): choice is FriendRecipient => choice.friend !== null,
      ) ? (
        <SharedStart
          engineKey={engine.key}
          people={people}
          selected={selected}
          bots={picked}
          labels={labels}
          online={engine.status === "online"}
          privateDraft={privateDraft}
          onBack={onBack}
          name={title}
          onName={setTitle}
          onReviewChange={setReviewing}
        />
      ) : (
        <div
          className="
            flex shrink-0 flex-col gap-1 border-t border-border px-4 py-3
            phone-stage:py-1
            recipient-short:max-lg:py-0
          "
        >
          {shared || unavailable.length > 0 ? (
            <p role="alert" className="pb-2 text-sm text-destructive">
              {botCount > botLimit
                ? `Choose up to ${String(MAX_ROOM_BOTS)} bots for a chat with friends.`
                : "A recipient is no longer available. Remove them to continue."}
            </p>
          ) : null}
          {existing ? (
            <ExistingChat
              title={existing.title}
              disabled={disabled}
              onOpen={() => {
                navigate("chat", String(existing.id));
              }}
            />
          ) : null}
          <div className={cn("grid gap-2", onBack && !shared && "grid-cols-2")}>
            {onBack ? (
              <Button variant="secondary" disabled={disabled} onClick={onBack}>
                Cancel
              </Button>
            ) : null}
            {shared ? null : (
              <Button
                className="min-w-0 px-2 whitespace-normal"
                disabled={disabled || to.length === 0 || unavailable.length > 0}
                onClick={() => {
                  onChoose(to);
                }}
              >
                Write message
              </Button>
            )}
          </div>
        </div>
      )}
    </PickerFrame>
  );
}
