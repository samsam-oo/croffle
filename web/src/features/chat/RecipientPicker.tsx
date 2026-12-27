import { Check, SearchIcon, XIcon } from "lucide-react";
import {
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { moveInList } from "../ai/floatingList";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ChatRoom, ChatTree, Engine } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { ProfileAvatar } from "../people/ProfileAvatar";
import { MAX_ROOM_BOTS, type PeopleApi } from "../people/types";
import { archiveIndex, isUnusedPrimary } from "../roster/explorer";
import { navigate } from "../shell/navigation";
import {
  Button,
  cn,
  composes,
  DialogContent,
  DialogDescription,
  DialogTitle,
  Input,
} from "../../ui";
import { ExistingChat } from "./ExistingChat";
import { PlainText } from "./PlainText";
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

function Choice({
  label,
  avatar,
  owner,
  note,
  checked,
  disabled,
  onSelect,
}: {
  readonly label: string;
  readonly avatar: ReactNode;
  readonly owner?: string;
  readonly note: ReactNode;
  readonly checked: boolean;
  readonly disabled: boolean;
  readonly onSelect: () => void;
}) {
  const noteId = useId();
  return (
    <li className="flex">
      <Button
        variant="ghost"
        className="
          min-w-0 flex-1 justify-start gap-3 px-2 py-1 text-left text-base
          font-normal text-foreground
          aria-checked:bg-muted aria-checked:text-foreground
          aria-checked:hover:bg-secondary aria-checked:hover:text-foreground
          aria-checked:active:bg-secondary
        "
        role="checkbox"
        aria-checked={checked}
        aria-describedby={note ? noteId : undefined}
        title={label}
        disabled={disabled}
        onClick={onSelect}
      >
        <span className="shrink-0 py-1">{avatar}</span>
        <span className="flex min-w-0 flex-1 flex-col">
          <bdi className="truncate font-medium">
            <PlainText text={label} strict />
          </bdi>{" "}
          {owner ? <span className="sr-only">({owner})</span> : null}
          {owner || note ? (
            <span
              aria-hidden="true"
              className="truncate text-xs text-muted-foreground"
            >
              {owner}
              {owner && note ? " · " : null}
              {note ? (
                <span id={noteId} aria-hidden="true">
                  {note}
                </span>
              ) : null}
            </span>
          ) : null}
        </span>
        <span
          aria-hidden="true"
          className={cn(
            "flex size-5 shrink-0 items-center justify-center rounded-sm border",
            checked
              ? "border-primary bg-primary text-primary-foreground"
              : "border-muted-foreground/60",
          )}
        >
          {checked ? <Check className="size-4" /> : null}
        </span>
      </Button>
    </li>
  );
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
  const selected: Selection[] = picks.map(
    ({ key }) =>
      friends.find((choice) => choice.key === key) ?? { key, friend: null },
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
  const listId = useId();
  const list = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const composition = useRef({
    active: false,
    confirmed: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });
  const [query, setQuery] = useState("");
  const {
    people: persons,
    mine,
    received,
  } = useMemo(
    () => searchRecipients(query, friends, bots, labels),
    [query, friends, bots, labels],
  );
  const searchFor = (value: string) => {
    setQuery(value);
    if (list.current) list.current.scrollTop = 0;
  };
  const continueSearch = () => {
    // Browsing without a query shouldn't raise the phone keyboard.
    if (wide || query !== "") search.current?.focus();
    if (query !== "") searchFor("");
  };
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
  const inSearch = (event: KeyboardEvent<HTMLInputElement>) => {
    const ime = composition.current;
    const confirming = event.timeStamp - ime.endedAt < 100;
    ime.endedAt = Number.NEGATIVE_INFINITY;
    if (ime.active || composes(event.nativeEvent)) {
      ime.confirmed = event.key === "Enter";
      return;
    }
    if (event.key === "Backspace" && query === "") {
      if (event.repeat) return;
      event.preventDefault();
      const bot = to.at(-1);
      const pick = picks.at(-1);
      if (bot !== undefined) removeBot(bot);
      else if (pick) select(pick);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (event.repeat || confirming || query.trim() === "") return;
      // Never skip a disabled first match to pick a different audience.
      list.current?.querySelector<HTMLButtonElement>("ul button")?.click();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      moveInList(event, list.current);
    }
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
            <Choice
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
  const panel = (
    <div
      role="group"
      aria-label="Recipients"
      className="flex min-h-0 flex-1 flex-col"
    >
      <header
        className="
          flex shrink-0 items-center gap-2 px-4 py-3
          phone-stage:py-2
          recipient-short:py-1
        "
      >
        {onBack ? (
          <div
            className="
              pr-10
              recipient-short:flex recipient-short:min-h-10
              recipient-short:flex-wrap recipient-short:items-center
              recipient-short:gap-x-2
              recipient-short:max-lg:min-h-6
            "
          >
            <DialogTitle
              className="
                text-xl
                recipient-short:text-lg
              "
            >
              New chat
            </DialogTitle>
            <DialogDescription className="recipient-short:text-xs">
              {count}
            </DialogDescription>
          </div>
        ) : (
          <>
            <div className="lg:hidden">{navigation}</div>
            <div>
              <h2 className="text-xl font-semibold">New chat</h2>
              <p className="text-sm text-muted-foreground">{count}</p>
            </div>
          </>
        )}
      </header>
      {reviewing ? null : (
        <>
          <div
            className="
              relative mx-4 mb-2 flex shrink-0 items-center
              recipient-short:mb-1
            "
          >
            <SearchIcon
              aria-hidden="true"
              className="
                pointer-events-none absolute left-3 size-4 text-muted-foreground
              "
            />
            <Input
              ref={search}
              type="search"
              aria-label={SEARCH}
              aria-controls={listId}
              placeholder={SEARCH}
              autoComplete="off"
              spellCheck={false}
              disabled={disabled}
              value={query}
              onChange={(event) => {
                searchFor(event.target.value);
              }}
              onCompositionStart={() => {
                composition.current.active = true;
                composition.current.confirmed = false;
              }}
              onCompositionEnd={(event) => {
                const ime = composition.current;
                ime.active = false;
                // Safari may send the confirming Enter after compositionend.
                ime.endedAt = ime.confirmed
                  ? Number.NEGATIVE_INFINITY
                  : event.timeStamp;
              }}
              onKeyDown={inSearch}
              className="recipient-search px-10"
            />
            {query !== "" ? (
              <Button
                variant="ghost"
                size="icon"
                aria-label="Clear search"
                className="absolute right-1"
                disabled={disabled}
                onClick={continueSearch}
              >
                <XIcon aria-hidden="true" className="size-4" />
              </Button>
            ) : null}
          </div>
          <div
            id={listId}
            ref={list}
            onKeyDown={(event) => {
              moveInList(event, list.current);
            }}
            className="
              min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 py-1
              recipient-short:max-lg:min-h-8 recipient-short:max-lg:py-0
            "
          >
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
            {mine.length === 0 &&
            persons.length === 0 &&
            received.length === 0 ? (
              <p
                role="status"
                className="px-2 py-4 text-center text-sm text-muted-foreground"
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
                    <Choice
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
          </div>
        </>
      )}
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
    </div>
  );

  const escape = (event: globalThis.KeyboardEvent) => {
    if (
      disabled ||
      (!reviewing && composition.current.active) ||
      composes(event)
    ) {
      event.preventDefault();
    } else if (!reviewing && query !== "") {
      event.preventDefault();
      continueSearch();
    }
  };
  return onBack ? (
    <DialogContent
      className="
        recipient-panel gap-0 overflow-hidden rounded-xl p-0 shadow-md
        sm:w-full
        md:w-full
        lg:w-full
        xl:w-full
      "
      data-reviewing={reviewing || undefined}
      data-compact={
        rowCount <= 2 ? "small" : rowCount <= 4 ? "medium" : undefined
      }
      onOpenAutoFocus={(event) => {
        event.preventDefault();
        if (wide) search.current?.focus();
        else if (event.currentTarget instanceof HTMLElement)
          event.currentTarget.focus({ preventScroll: true });
      }}
      onCloseAutoFocus={(event) => {
        event.preventDefault();
      }}
      onEscapeKeyDown={escape}
      onInteractOutside={(event) => {
        if (disabled) event.preventDefault();
      }}
    >
      {panel}
    </DialogContent>
  ) : (
    <div
      className="
        recipient-panel mx-auto flex min-h-0 w-full flex-col safe-bottom
      "
      data-reviewing={reviewing || undefined}
      onKeyDown={(event) => {
        if (event.key === "Escape") escape(event.nativeEvent);
      }}
    >
      {panel}
    </div>
  );
}
