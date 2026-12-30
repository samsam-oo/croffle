import { XIcon } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";

import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ChatRoom, ChatTree, Engine } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { shownTitle } from "../labels";
import { handle } from "../people/address";
import { ProfileAvatar } from "../people/ProfileAvatar";
import { MAX_ROOM_BOTS, type PeopleApi } from "../people/types";
import { archiveIndex, isUnusedPrimary } from "../roster/explorer";
import { navigate } from "../shell/navigation";
import { t } from "../../i18n";
import { Button, cn } from "../../ui";
import { ExistingChat } from "./ExistingChat";
import { PickerChoice, PickerFrame, usePickerSearch } from "./Picker";
import { searchRecipients } from "./recipientSearch";
import {
  friendRecipients,
  MAX_FRIENDS,
  toggleRecipient,
  type FriendPick,
  type FriendRecipient,
  type RecipientPick,
  type Recipients,
  type Selection,
} from "./recipients";
import { SharedStart } from "./SharedStart";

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
      <span className="sr-only">
        {t("composer.recipients.unavailable.before")}
      </span>{" "}
      {t("composer.recipients.unavailable")}{" "}
      <span className="sr-only">
        {t("composer.recipients.unavailable.after")}
      </span>
      <XIcon aria-hidden="true" className="size-4" />
    </Button>
  );
}

/** Only explicit choices can follow a friend into a shared chat. Resolve all
 * names and availability against live contacts; revoked choices stay removable. */
export function RecipientPicker({
  navigation,
  engine,
  labels,
  people,
  initial,
  wide,
  onBack,
  onChoose,
}: {
  readonly navigation?: ReactNode;
  readonly engine: Engine;
  readonly labels: ReadonlyMap<number, string>;
  readonly people: PeopleApi | null;
  readonly initial: Recipients;
  readonly wide: boolean;
  readonly onBack: (() => void) | undefined;
  readonly onChoose: (to: Recipients) => void;
}) {
  const { bots, tree } = engine;
  const contacts = people?.contacts;
  const { friends, canGroup } = useMemo(() => {
    const friends = friendRecipients(contacts ?? []);
    const first = friends[0]?.friend.id;
    return {
      friends,
      canGroup: friends.some(({ friend }) => friend.id !== first),
    };
  }, [contacts]);
  const [{ inherited, explicit }, setSelection] = useState<Selection>(() => ({
    inherited: initial,
    explicit: [],
  }));
  const [title, setTitle] = useState("");
  const { myBots, picks, friendCount } = useMemo(() => {
    const myBots: number[] = [];
    const picks: FriendPick[] = [];
    let friendCount = 0;
    for (const pick of explicit) {
      if (typeof pick === "number") myBots.push(pick);
      else {
        picks.push(pick);
        if (pick.botId === null) friendCount++;
      }
    }
    return { myBots, picks, friendCount };
  }, [explicit]);
  if (friendCount < 2 && title !== "") setTitle("");
  const { selected, revoked } = useMemo(() => {
    const selected: FriendRecipient[] = [];
    const revoked: FriendPick[] = [];
    for (const pick of picks) {
      const choice = friends.find((item) => item.key === pick.key);
      if (choice) selected.push(choice);
      else revoked.push(pick);
    }
    return { selected, revoked };
  }, [picks, friends]);
  const shared = picks.length > 0;
  const disabled = engine.status === "online" && people?.busy === true;
  const to = useMemo(() => {
    if (inherited.length === 0) return myBots;
    if (myBots.length === 0) return inherited;
    return [...inherited, ...myBots];
  }, [inherited, myBots]);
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
    return searchRecipients("", selected, mine, labels);
  }, [selectedOnly, query, friends, bots, labels, selected, to]);
  const select = (pick: RecipientPick) => {
    setSelection((current) => toggleRecipient(current, pick));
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
    const last = explicit.at(-1) ?? inherited.at(-1);
    if (last !== undefined) select(last);
  };

  const choices = (title: string, rows: readonly FriendRecipient[]) =>
    rows.length === 0 ? null : (
      <ul aria-label={title}>
        {rows.map(({ friend, bot, key, label }) => {
          const checked = picks.some((pick) => pick.key === key);
          const needsOwner = !picks.some((pick) => pick.key === friend.id);
          const removesBots =
            bot === null &&
            checked &&
            picks.some(
              (pick) => pick.owner === friend.id && pick.botId !== null,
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
                  ? handle(friend.username)
                  : t("composer.recipients.botOf", {
                      owner: handle(friend.username),
                    })
              }
              removesBots={
                bot === null && (friend.bots.length > 0 || removesBots)
                  ? removesBots
                  : undefined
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
                select({ key, owner: friend.id, botId: bot?.id ?? null });
              }}
            />
          );
        })}
      </ul>
    );

  const count = (
    <span role="status">
      {t("composer.recipients.count", {
        people: friendCount + 1,
        maxPeople: MAX_FRIENDS + 1,
        bots: botCount,
        maxBots: botLimit,
      })}
    </span>
  );
  const rowCount = friends.length + bots.length;
  return (
    <PickerFrame
      title={t("composer.new")}
      count={count}
      group={t("composer.recipients")}
      navigation={navigation}
      wide={wide}
      disabled={disabled}
      rowCount={rowCount}
      canGroup={canGroup}
      searchLabel={t("composer.recipients.searchLabel")}
      filter={filter}
      onAddressKey={addressKey}
      onBack={onBack}
      rows={
        <>
          {query === "" ? (
            <>
              {revoked.map((pick) => (
                <Unavailable
                  key={pick.key}
                  disabled={disabled}
                  onRemove={() => {
                    select(pick);
                  }}
                />
              ))}
              {unavailable.map((id) => (
                <Unavailable
                  key={id}
                  disabled={disabled}
                  onRemove={() => {
                    select(id);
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
              className="px-2 py-4 text-center text-base text-muted-foreground"
            >
              {t(
                rowCount === 0
                  ? "composer.recipients.none"
                  : "composer.recipients.noMatch",
              )}
            </p>
          ) : null}
          {choices(t("composer.recipients.friends"), persons)}
          {mine.length > 0 ? (
            <ul aria-label={t("composer.recipients.myBots")}>
              {mine.map(({ id, name }) => {
                const checked = to.includes(id);
                const lead = !shared && to.length > 1 && id === to[0];
                return (
                  <PickerChoice
                    key={id}
                    label={labels.get(id) ?? name}
                    avatar={<BotAvatar name={name} botId={id} />}
                    lead={lead}
                    checked={checked}
                    disabled={disabled || (!checked && botCount >= botLimit)}
                    onSelect={() => {
                      select(id);
                    }}
                  />
                );
              })}
            </ul>
          ) : null}
          {choices(t("composer.recipients.sharedBots"), received)}
        </>
      }
    >
      {shared &&
      botCount <= MAX_ROOM_BOTS &&
      people !== null &&
      revoked.length === 0 ? (
        <SharedStart
          engineKey={engine.key}
          tree={tree}
          people={people}
          picks={picks}
          bots={myBots}
          unavailable={unavailable.length > 0}
          online={engine.status === "online"}
          onBack={onBack}
          name={title}
          onName={setTitle}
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
                ? t("composer.recipients.tooManyBots", { max: MAX_ROOM_BOTS })
                : t("composer.recipients.gone")}
            </p>
          ) : null}
          {existing ? (
            <ExistingChat
              title={shownTitle(existing.title)}
              disabled={disabled}
              onOpen={() => {
                navigate("chat", String(existing.id));
              }}
            />
          ) : null}
          <div className={cn("grid gap-2", onBack && !shared && "grid-cols-2")}>
            {onBack ? (
              <Button variant="secondary" disabled={disabled} onClick={onBack}>
                {t("composer.recipients.cancel")}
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
                {t("composer.recipients.write")}
              </Button>
            )}
          </div>
        </div>
      )}
    </PickerFrame>
  );
}
