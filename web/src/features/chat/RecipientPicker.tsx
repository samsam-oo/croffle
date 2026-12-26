import { Check, ChevronRight, Circle, SearchIcon, XIcon } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { moveInList } from "../ai/floatingList";
import { BotAvatar } from "../bots/BotAvatar";
import type { Engine } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { ProfileAvatar } from "../people/ProfileAvatar";
import { MAX_ROOM_BOTS, type PeopleApi } from "../people/types";
import { Button, cn, composes, Input } from "../../ui";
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
const FILTERS = ["All", "Friends", "My bots", "Shared bots"] as const;
type Filter = (typeof FILTERS)[number];

function recipientName(choice: Selection): string {
  if (choice.friend === null) return "Unavailable";
  const { friend, bot, label } = choice;
  return bot === null
    ? `${label} (@${friend.username})`
    : `${label} (bot of @${friend.username})`;
}

function Chip({
  avatar,
  name,
  disabled,
  onRemove,
}: {
  readonly avatar: ReactNode;
  readonly name: string;
  readonly disabled: boolean;
  readonly onRemove: () => void;
}) {
  return (
    <Button
      size="sm"
      variant="secondary"
      title={`Remove ${name}`}
      disabled={disabled}
      className="max-w-full gap-1 rounded-full px-2 text-sm"
      onClick={onRemove}
    >
      {avatar}
      <span className="sr-only">Remove</span>{" "}
      <bdi className="min-w-0 truncate">
        <PlainText text={name} strict />
      </bdi>{" "}
      <span className="sr-only">from recipients</span>
      <XIcon
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
    </Button>
  );
}

/** A chevron opens a private draft. A circle always changes the selection. */
function Choice({
  action,
  label,
  avatar,
  detail,
  note,
  checked,
  disabled,
  onSelect,
}: {
  readonly action: string | undefined;
  readonly label: string;
  readonly avatar: ReactNode;
  readonly detail: string | undefined;
  readonly note: string | undefined;
  readonly checked: boolean | undefined;
  readonly disabled: boolean;
  readonly onSelect: () => void;
}) {
  const noteId = useId();
  const Icon = checked === undefined ? ChevronRight : checked ? Check : Circle;
  return (
    <li className="flex">
      <Button
        variant="ghost"
        className="
          min-w-0 flex-1 justify-start gap-3 px-2 py-1 text-left text-base
          font-normal whitespace-normal text-foreground
          aria-pressed:bg-muted aria-pressed:text-foreground
          aria-pressed:hover:bg-secondary aria-pressed:hover:text-foreground
          aria-pressed:active:bg-secondary
        "
        aria-describedby={note ? noteId : undefined}
        title={label}
        aria-pressed={checked}
        disabled={disabled}
        onClick={onSelect}
      >
        {avatar}
        <span className="flex min-w-0 flex-1 flex-col">
          {action ? <span className="sr-only">{action}</span> : null}{" "}
          <bdi className="truncate font-medium">
            <PlainText text={label} strict />
          </bdi>{" "}
          {detail || note ? (
            <span className="text-xs wrap-anywhere text-muted-foreground">
              {detail}
              {note ? (
                <span id={noteId} aria-hidden="true">
                  {detail ? " · " : null}
                  {note}
                </span>
              ) : null}
            </span>
          ) : null}
        </span>
        <Icon
          aria-hidden="true"
          className={cn("size-4 shrink-0", !checked && "text-muted-foreground")}
        />
      </Button>
    </li>
  );
}

/**
 * Edits stay here until a private choice is applied or a room opens. Only
 * IDs survive a roster refresh: check names and grants against live contacts.
 */
export function RecipientPicker({
  headingId,
  navigation,
  engine,
  labels,
  people,
  initial,
  multiple,
  privateDraft,
  wide,
  onBack,
  onChoose,
}: {
  readonly headingId: string;
  readonly navigation: ReactNode;
  readonly engine: Engine;
  readonly labels: ReadonlyMap<number, string>;
  readonly people: PeopleApi | null;
  readonly initial: Recipients;
  readonly multiple: boolean;
  readonly privateDraft: boolean;
  readonly wide: boolean;
  readonly onBack: (() => void) | undefined;
  readonly onChoose: (to: Recipients) => void;
}) {
  const { bots } = engine;
  const contacts = people?.contacts;
  const friends = useMemo(() => friendRecipients(contacts ?? []), [contacts]);
  // A draft can be prefilled from the last chat. Only explicit picks made
  // here can follow a person into a shared chat, in either selection order.
  const [inherited, setInherited] = useState(initial);
  const [picked, setPicked] = useState<Recipients>([]);
  const [group, setGroup] = useState(multiple);
  const [picks, setPicks] = useState<readonly FriendPick[]>([]);
  const [title, setTitle] = useState("");
  const [suggestedBot, setSuggestedBot] = useState<number | null>(null);
  const selected: Selection[] = picks.map(
    ({ key }) =>
      friends.find((choice) => choice.key === key) ?? { key, friend: null },
  );
  const shared = picks.length > 0;
  const disabled = shared && people?.busy === true;
  const friendCount = picks.filter(({ key, owner }) => key === owner).length;
  const botCount = picked.length + picks.length - friendCount;
  const atLimit = friendCount >= MAX_FRIENDS;
  const botsFull = botCount >= MAX_ROOM_BOTS;
  const to = inherited.length === 0 ? picked : [...inherited, ...picked];
  const empty = !shared && to.length === 0;
  const chips = useRef<HTMLDivElement>(null);
  const added = useRef<number | null>(null);
  // Friend chips precede my bots, so the last pick need not be at the end.
  // Reveal it without moving focus out of search or the list.
  useLayoutEffect(() => {
    if (added.current === null) return;
    const chip = chips.current?.children.item(added.current);
    added.current = null;
    if (typeof chip?.scrollIntoView === "function") {
      chip.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [picks, picked]);
  const listId = useId();
  const list = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const composition = useRef({
    active: false,
    confirmed: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("All");
  const all = useMemo(
    () => searchRecipients("", friends, bots, labels),
    [friends, bots, labels],
  );
  const filters = FILTERS.filter(
    (item) =>
      item === "All" ||
      (item === "Friends" && all.people.length > 0) ||
      (item === "My bots" && all.mine.length > 0) ||
      (item === "Shared bots" && all.received.length > 0),
  );
  const active = filters.includes(filter) ? filter : "All";
  const matches =
    query === "" ? all : searchRecipients(query, friends, bots, labels);
  const show = (item: Filter) => active === "All" || active === item;
  const persons = show("Friends") ? matches.people : [];
  const mine = show("My bots") ? matches.mine : [];
  const received = show("Shared bots") ? matches.received : [];
  const searchFor = (value: string) => {
    setQuery(value);
    if (list.current) list.current.scrollTop = 0;
  };
  const continueSearch = () => {
    // Don't raise a phone keyboard just for browsing the unfiltered list.
    if (wide || query !== "") search.current?.focus();
    if (query !== "") searchFor("");
  };
  const select = (pick: FriendPick) => {
    if (!shared) {
      setSuggestedBot(inherited.length === 1 ? (inherited[0] ?? null) : null);
      setInherited([]);
      setGroup(true);
    }
    const next = toggleFriend(picks, pick);
    if (next.length > picks.length) added.current = next.length - 1;
    setPicks(next);
    if (next.filter(({ key, owner }) => key === owner).length < 2) setTitle("");
    continueSearch();
  };
  const chooseBot = (id: number) => {
    if (!group) {
      onChoose([id]);
      return;
    }
    if (inherited.includes(id)) {
      setInherited(inherited.filter((bot) => bot !== id));
    } else if (picked.includes(id)) {
      setPicked(picked.filter((bot) => bot !== id));
    } else {
      added.current = picks.length + to.length;
      setPicked([...picked, id]);
    }
    if (id === suggestedBot) setSuggestedBot(null);
    continueSearch();
  };
  const remove = (index: number) => {
    const pick = picks[index];
    if (pick !== undefined) {
      select(pick);
      return;
    }
    const id = to[index - picks.length];
    if (id === undefined) return;
    if (!group) {
      setInherited(inherited.filter((bot) => bot !== id));
      setGroup(true);
      continueSearch();
    } else chooseBot(id);
  };
  const inSearch = (event: KeyboardEvent<HTMLInputElement>) => {
    const ime = composition.current;
    const confirming = event.timeStamp - ime.endedAt < 100;
    ime.endedAt = Number.NEGATIVE_INFINITY;
    if (ime.active || composes(event.nativeEvent)) {
      ime.confirmed = event.key === "Enter";
      return;
    }
    if (event.key === "Backspace" && query === "" && !empty) {
      event.preventDefault();
      if (!event.repeat) remove(selected.length + to.length - 1);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (event.repeat || confirming || query.trim() === "") return;
      // Never skip a disabled first match to pick a different audience.
      list.current?.querySelector("button")?.click();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      moveInList(event, list.current);
    }
  };

  const choices = (title: string, rows: readonly FriendRecipient[]) =>
    rows.length === 0 ? null : (
      <>
        {active === "All" ? (
          <h3 className="px-2 pt-2 pb-1 text-sm font-semibold">{title}</h3>
        ) : null}
        <ul aria-label={title}>
          {rows.map((choice) => {
            const { friend, bot, label } = choice;
            const checked = picks.some(({ key }) => key === choice.key);
            const needsOwner = !picks.some(({ key }) => key === friend.id);
            const removesBots =
              bot === null &&
              checked &&
              picks.some(
                ({ owner, key }) => owner === friend.id && key !== owner,
              );
            const action = checked ? "Remove" : "Add";
            return (
              <Choice
                key={choice.key}
                label={label}
                action={action}
                avatar={
                  bot === null ? (
                    <ProfileAvatar name={friend.name} avatar={friend.avatar} />
                  ) : (
                    <BotAvatar name={bot.name} />
                  )
                }
                detail={
                  bot === null
                    ? `(@${friend.username})`
                    : `(bot of @${friend.username})`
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
                  (!checked && bot !== null && botsFull)
                }
                onSelect={() => {
                  select({ key: choice.key, owner: friend.id });
                }}
              />
            );
          })}
        </ul>
      </>
    );

  return (
    <div
      role="group"
      aria-label="Recipients"
      className="
        mx-auto flex min-h-0 w-full recipient-width flex-1 flex-col gap-2
        overflow-y-auto overscroll-contain px-3 pt-1 safe-bottom
        lg:gap-3 lg:pt-8
        new-chat-short:gap-1
      "
      onKeyDown={(event) => {
        if (
          event.key !== "Escape" ||
          disabled ||
          event.defaultPrevented ||
          composition.current.active ||
          composes(event.nativeEvent)
        )
          return;
        if (query !== "") {
          event.preventDefault();
          searchFor("");
          search.current?.focus();
        } else if (onBack && !(event.target instanceof HTMLTextAreaElement)) {
          event.preventDefault();
          onBack();
        }
      }}
    >
      <header className="flex min-h-12 shrink-0 items-center gap-2">
        <div className="lg:hidden">{navigation}</div>
        <h2
          id={headingId}
          className="
            flex-1 text-lg font-semibold
            sm:text-xl
          "
        >
          New chat
        </h2>
        {onBack ? (
          <Button
            variant="ghost"
            size="sm"
            className="px-2 text-sm"
            disabled={disabled}
            onClick={onBack}
          >
            Back to draft
          </Button>
        ) : null}
      </header>
      <div className="relative flex shrink-0 items-center">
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
          autoFocus={wide && onBack !== undefined}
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
          className="pl-10"
        />
      </div>
      {!empty || (!group && bots.length > 1) ? (
        <div className="flex shrink-0 items-start gap-2">
          <div
            ref={chips}
            className="
              -m-1 flex min-w-0 flex-1 gap-1 overflow-x-auto p-1
              sm:max-h-24 sm:flex-wrap sm:overflow-y-auto
            "
          >
            {selected.map((choice, index) => (
              <Chip
                key={choice.key}
                name={recipientName(choice)}
                avatar={
                  choice.friend === null ? null : choice.bot === null ? (
                    <ProfileAvatar
                      name={choice.friend.name}
                      avatar={choice.friend.avatar}
                      size="sm"
                    />
                  ) : (
                    <BotAvatar name={choice.bot.name} size="sm" />
                  )
                }
                disabled={disabled}
                onRemove={() => {
                  remove(index);
                }}
              />
            ))}
            {to.map((id, index) => {
              const label = labels.get(id) ?? "Unavailable";
              return (
                <Chip
                  key={id}
                  name={label}
                  avatar={
                    <BotAvatar
                      name={bots.find((bot) => bot.id === id)?.name ?? label}
                      size="sm"
                    />
                  }
                  disabled={disabled}
                  onRemove={() => {
                    remove(selected.length + index);
                  }}
                />
              );
            })}
          </div>
          {!shared && !group && bots.length > 1 ? (
            <Button
              variant="ghost"
              size="sm"
              className="px-2 text-sm"
              onClick={() => {
                setGroup(true);
                continueSearch();
              }}
            >
              Select multiple
            </Button>
          ) : null}
        </div>
      ) : null}
      {filters.length > 2 ? (
        <div
          role="group"
          aria-label="Recipient filters"
          className="
            -m-1 flex shrink-0 gap-1 overflow-x-auto p-1
            sm:flex-wrap
          "
        >
          {filters.map((item) => (
            <Button
              key={item}
              variant="ghost"
              size="sm"
              aria-pressed={item === active}
              aria-controls={listId}
              className="
                flex-auto rounded-full px-2
                sm:flex-none sm:px-3 sm:text-sm
              "
              onClick={() => {
                setFilter(item);
                if (list.current) list.current.scrollTop = 0;
              }}
            >
              {item}
            </Button>
          ))}
        </div>
      ) : null}
      <div
        id={listId}
        ref={list}
        onKeyDown={(event) => {
          moveInList(event, list.current);
        }}
        className="-mx-1 min-h-24 overflow-y-auto p-1"
      >
        {mine.length === 0 && persons.length === 0 && received.length === 0 ? (
          <p
            role="status"
            className="px-2 py-4 text-center text-sm text-muted-foreground"
          >
            {filters.length === 1
              ? "Add a friend or create a bot to start a chat."
              : "No matching friends or bots"}
          </p>
        ) : null}
        {choices("Friends", persons)}
        {mine.length > 0 ? (
          <>
            <div
              className="
                flex flex-wrap items-baseline justify-between gap-1 px-2 pt-2
                pb-1
              "
            >
              <h3 className="text-sm font-semibold">My bots</h3>
              <span className="text-xs text-muted-foreground">
                {shared
                  ? "Bring bots to this chat"
                  : group
                    ? "Select one or more"
                    : "Choose one for a private chat"}
              </span>
            </div>
            <ul aria-label="My bots">
              {mine.map((bot) => {
                const label = labels.get(bot.id) ?? bot.name;
                const checked = to.includes(bot.id);
                const lead = !shared && to.length > 1 && bot.id === to[0];
                const fromDraft =
                  group && friends.length > 0 && inherited.includes(bot.id);
                const toggle = checked ? "Remove" : shared ? "Bring" : "Add";
                return (
                  <Choice
                    key={bot.id}
                    label={label}
                    action={group ? toggle : undefined}
                    avatar={<BotAvatar name={bot.name} />}
                    detail={!group && lead ? "Lead" : undefined}
                    note={
                      fromDraft
                        ? "Private draft only"
                        : group && lead
                          ? "Lead"
                          : undefined
                    }
                    checked={group ? checked : undefined}
                    disabled={
                      disabled ||
                      (group &&
                        !checked &&
                        (shared ? botsFull : to.length >= MAX_MEMBERS))
                    }
                    onSelect={() => {
                      chooseBot(bot.id);
                    }}
                  />
                );
              })}
            </ul>
          </>
        ) : null}
        {choices("Shared bots", received)}
      </div>
      {shared ? (
        <p
          role="status"
          className="shrink-0 px-1 text-xs text-muted-foreground"
        >
          {friendCount + 1} people{atLimit ? " (max)" : ""} · {botCount}{" "}
          {botCount === 1 ? "bot" : "bots"}
          {botCount === MAX_ROOM_BOTS ? " (max)" : ""}
        </p>
      ) : null}
      {!shared ? (
        group ? (
          <div
            className="
              flex shrink-0 items-center justify-between gap-2 border-t
              border-border py-2
            "
          >
            <span className="text-sm text-muted-foreground">
              {empty ? "Select people or bots" : "Private chat"}
            </span>
            <Button
              disabled={empty || to.some((id) => !labels.has(id))}
              onClick={() => {
                onChoose(to);
              }}
            >
              Write message
            </Button>
          </div>
        ) : null
      ) : botCount > MAX_ROOM_BOTS ? (
        <p role="alert" className="shrink-0 px-2 py-2 text-sm text-destructive">
          Choose up to {MAX_ROOM_BOTS} bots for a chat with friends.
        </p>
      ) : people !== null &&
        selected.every(
          (choice): choice is FriendRecipient => choice.friend !== null,
        ) ? (
        <SharedStart
          people={people}
          selected={selected}
          bots={picked}
          labels={labels}
          online={engine.status === "online"}
          privateDraft={privateDraft}
          suggestedBot={botsFull ? null : suggestedBot}
          onBring={chooseBot}
          name={title}
          onName={setTitle}
        />
      ) : (
        <p role="alert" className="shrink-0 px-2 py-2 text-sm text-destructive">
          A friend or bot is no longer available. Remove the unavailable
          recipient to continue.
        </p>
      )}
    </div>
  );
}
