import {
  ArrowLeftRight,
  Check,
  ChevronDown,
  Plus,
  SearchIcon,
  XIcon,
} from "lucide-react";
import {
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { moveInList, useFloatingList } from "../ai/floatingList";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { ProfileAvatar } from "../people/ProfileAvatar";
import {
  BottomSheetContent,
  Button,
  cn,
  composes,
  Dialog,
  DialogClose,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
  Input,
} from "../../ui";
import { PlainText } from "./PlainText";
import { searchRecipients } from "./recipientSearch";
import {
  MAX_FRIENDS,
  namesOf,
  toggleFriend,
  type FriendRecipient,
  type Recipients,
  type Selection,
} from "./recipients";

const SEARCH = "Search friends and bots";
const NO_RESULTS = { people: [], mine: [], received: [] };

function recipientName(choice: Selection): string {
  if (choice.friend === null) return "Unavailable";
  const { friend, bot, label } = choice;
  return bot === null
    ? `${label} (@${friend.username})`
    : `${label} (bot of @${friend.username})`;
}

function Chip({
  label,
  avatar,
  name,
  disabled,
  onRemove,
}: {
  readonly label: string;
  readonly avatar?: ReactNode;
  readonly name: string;
  readonly disabled: boolean;
  readonly onRemove: () => void;
}) {
  return (
    <Button
      size="sm"
      variant="secondary"
      aria-label={`Remove ${name} from recipients`}
      title={`Remove ${name}`}
      disabled={disabled}
      className="max-w-full gap-1 rounded-full px-2 text-sm"
      onClick={onRemove}
    >
      {avatar}
      <bdi className="min-w-0 truncate">
        <PlainText text={label} strict />
      </bdi>
      <XIcon
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
    </Button>
  );
}

const ROW = `
  min-w-0 flex-1 justify-start gap-2 px-2 py-1 text-left font-normal
  whitespace-normal text-foreground
  aria-pressed:bg-muted aria-pressed:text-foreground
  aria-pressed:hover:bg-secondary aria-pressed:hover:text-foreground
  aria-pressed:active:bg-secondary
`;

function FriendChoice({
  choice,
  current,
  disabled,
  onSelect,
}: {
  readonly choice: FriendRecipient;
  readonly current: Selection | undefined;
  readonly disabled: boolean;
  readonly onSelect: () => void;
}) {
  const { friend, bot, label } = choice;
  const on = current?.key === choice.key;
  const Icon = on ? Check : current ? ArrowLeftRight : Plus;
  const action = on ? "Remove" : current ? "Switch to" : "Add";
  const name = `${action} ${recipientName(choice)}`;
  return (
    <li className="flex">
      <Button
        variant="ghost"
        className={cn(ROW)}
        aria-label={name}
        title={name}
        aria-pressed={on}
        disabled={disabled}
        onClick={onSelect}
      >
        {bot === null ? (
          <ProfileAvatar name={friend.name} avatar={friend.avatar} />
        ) : (
          <BotAvatar name={bot.name} />
        )}
        <span
          className="
            flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2 wrap-anywhere
          "
        >
          <bdi className="font-medium">
            <PlainText text={label} strict />
          </bdi>
          <span className="text-xs text-muted-foreground">
            @{friend.username}
            {bot === null
              ? null
              : bot.allow_bots
                ? " · Other bots can ask"
                : " · Only people can ask"}
          </span>
        </span>
        {current && !on ? (
          <span className="text-xs text-muted-foreground">Switch</span>
        ) : null}
        <Icon aria-hidden="true" className="size-4 shrink-0" />
      </Button>
    </li>
  );
}

/**
 * Private bot names pick just that bot; + keeps the private group. A friend
 * or their bot switches to a shared audience, then rows toggle in place.
 * With friends selected, My bots toggles one bot for the shared chat.
 * Neither choosing a recipient nor switching audiences grants access.
 */
export function RecipientPicker({
  bots,
  labels,
  to,
  friends,
  selected,
  disabled,
  open,
  setOpen,
  onChoose,
  onSelect,
  wide,
  profile,
  children,
}: {
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly to: Recipients;
  readonly friends: readonly FriendRecipient[];
  readonly selected: readonly Selection[];
  readonly disabled: boolean;
  readonly open: boolean;
  readonly setOpen: (open: boolean) => void;
  readonly onChoose: (to: Recipients) => void;
  readonly onSelect: (next: readonly Selection[]) => void;
  readonly wide: boolean;
  readonly profile: ReactNode;
  readonly children: ReactNode;
}) {
  const listId = useId();
  const search = useRef<HTMLInputElement>(null);
  const focusOnOpen = useRef(false);
  const composition = useRef({
    active: false,
    confirmed: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });
  const [query, setQuery] = useState("");
  const shown = open && !disabled;
  const { root, trigger, list, close, onBlur } =
    useFloatingList<HTMLDivElement>(shown && wide, setOpen);
  const shared = selected.length > 0;
  const empty = !shared && to.length === 0;
  const names = selected.map(recipientName);
  if (to.length > 0) names.push(namesOf(to, labels));
  const show = () => {
    if (!shown) {
      setQuery("");
      setOpen(true);
    }
  };
  const filter = (value: string) => {
    setQuery(value);
    if (typeof list.current?.scrollTo === "function")
      list.current.scrollTo(0, 0);
  };
  const continueSearch = () => {
    // Don't raise the phone keyboard while browsing the unfiltered list.
    if (wide || query !== "") search.current?.focus();
    if (query !== "") filter("");
  };
  const pick = (id: number) => {
    if (shared) {
      onChoose(to[0] === id ? [] : [id]);
      continueSearch();
    } else {
      if (wide) close();
      else setOpen(false);
      onChoose([id]);
    }
  };
  const select = (choice: FriendRecipient) => {
    onSelect(toggleFriend(selected, choice));
    continueSearch();
  };
  const remove = (index: number) => {
    if (index < selected.length)
      onSelect(selected.filter((_, i) => i !== index));
    else onChoose(to.filter((_, i) => selected.length + i !== index));
    if (wide || shown) search.current?.focus();
    else trigger.current?.focus();
    show();
  };
  const { people, mine, received } = shown
    ? searchRecipients(query, friends, bots, labels)
    : NO_RESULTS;
  const atLimit = selected.length >= MAX_FRIENDS;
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
      // Use the visible order and the button's own disabled state. Never
      // skip a disabled match and pick a different audience instead.
      list.current?.querySelector("button")?.click();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      moveInList(event, list.current);
    }
  };

  const chips = (
    <>
      {selected.map((choice, index) => (
        <Chip
          key={choice.key}
          name={recipientName(choice)}
          label={
            choice.friend === null
              ? "Unavailable"
              : `${choice.label} · ${choice.bot === null ? "" : "Bot of "}@${choice.friend.username}`
          }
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
        const label = labels.get(id) ?? "Unknown bot";
        return (
          <Chip
            key={id}
            label={label}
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
    </>
  );
  const triggerButton = (
    <Button
      ref={trigger}
      variant="ghost"
      size="sm"
      aria-label={`To ${empty ? "Choose recipients" : names.join(", ")}`}
      aria-expanded={shown}
      aria-controls={shown ? listId : undefined}
      disabled={disabled}
      onClick={
        wide
          ? () => {
              if (shown) close();
              else {
                show();
                search.current?.focus();
              }
            }
          : undefined
      }
      className="min-w-0 gap-1 px-2 text-base"
    >
      To
      {empty && !wide ? (
        <span className="truncate font-normal">Choose recipients</span>
      ) : null}
      <ChevronDown
        aria-hidden="true"
        className={cn("size-4 shrink-0", shown && "rotate-180")}
      />
    </Button>
  );
  const choices = (title: string, rows: readonly FriendRecipient[]) =>
    rows.length === 0 ? null : (
      <>
        <h3
          className="
            px-2 pt-2 pb-1 text-sm font-semibold
            first:pt-0
          "
        >
          {title}
        </h3>
        <ul aria-label={title}>
          {rows.map((choice) => {
            const current = selected.find(
              ({ friend }) => friend?.id === choice.friend.id,
            );
            return (
              <FriendChoice
                key={choice.key}
                choice={choice}
                current={current}
                disabled={atLimit && current === undefined}
                onSelect={() => {
                  select(choice);
                }}
              />
            );
          })}
        </ul>
      </>
    );
  const field = (
    <div
      className={cn(
        "relative flex min-w-0 items-center",
        wide ? "grow basis-1/2" : "shrink-0 px-1",
      )}
    >
      <SearchIcon
        aria-hidden="true"
        className={cn(
          "pointer-events-none absolute size-4 text-muted-foreground",
          wide ? "left-2" : "left-4",
        )}
      />
      <Input
        ref={search}
        type="search"
        aria-label={SEARCH}
        aria-controls={shown ? listId : undefined}
        placeholder={SEARCH}
        autoComplete="off"
        spellCheck={false}
        disabled={disabled}
        value={shown ? query : ""}
        onFocus={show}
        onChange={(event) => {
          filter(event.target.value);
        }}
        onCompositionStart={() => {
          composition.current.active = true;
          composition.current.confirmed = false;
        }}
        onCompositionEnd={(event) => {
          const ime = composition.current;
          ime.active = false;
          // Safari may send the confirming Enter after compositionend.
          // If it already arrived, the next Enter belongs to the picker.
          ime.endedAt = ime.confirmed
            ? Number.NEGATIVE_INFINITY
            : event.timeStamp;
        }}
        onKeyDown={inSearch}
        className={cn(wide ? "bg-transparent py-1 pl-8" : "pl-10")}
      />
    </div>
  );
  const editor = (
    <div
      role={shown ? "group" : undefined}
      aria-label={shown ? "Recipients" : undefined}
      className={cn("flex min-w-0 flex-col gap-2", !wide && "min-h-24 flex-1")}
    >
      {wide ? (
        <div className="flex items-center gap-1">
          {triggerButton}
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1">
            {chips}
            {field}
          </div>
          {profile}
        </div>
      ) : (
        field
      )}
      {shown ? (
        <div
          id={listId}
          ref={list}
          onKeyDown={(event) => {
            moveInList(event, list.current);
          }}
          className={cn(
            "overflow-y-auto overscroll-contain p-1",
            wide ? "recipient-results" : "min-h-0 flex-1",
          )}
        >
          {mine.length === 0 && people.length === 0 && received.length === 0 ? (
            <p
              role="status"
              className="px-2 py-4 text-center text-sm text-muted-foreground"
            >
              No matching friends or bots
            </p>
          ) : null}
          {choices("Friends", people)}
          {mine.length > 0 ? (
            <>
              <div
                className="
                  flex flex-wrap items-baseline justify-between gap-1 px-2 pt-2
                  pb-1
                  first:pt-0
                "
              >
                <h3 className="text-sm font-semibold">My bots</h3>
                <span className="text-xs text-muted-foreground">
                  {shared ? "Bring one to this chat" : "Private chat"}
                </span>
              </div>
              <ul aria-label="My bots">
                {mine.map((bot) => {
                  const label = labels.get(bot.id) ?? bot.name;
                  const on = to.includes(bot.id);
                  const toggle = `${on ? "Remove" : shared ? "Bring" : "Add"} ${label}`;
                  const Icon = on
                    ? Check
                    : to.length > 0
                      ? ArrowLeftRight
                      : Plus;
                  return (
                    <li key={bot.id} className="flex items-center gap-1">
                      <Button
                        variant="ghost"
                        aria-label={shared ? toggle : undefined}
                        title={shared ? toggle : undefined}
                        aria-pressed={on}
                        onClick={() => {
                          pick(bot.id);
                        }}
                        className={cn(ROW)}
                      >
                        <BotAvatar name={bot.name} />
                        <bdi className="min-w-0 wrap-anywhere">
                          <PlainText text={label} strict />
                        </bdi>
                        {shared ? (
                          <Icon
                            aria-hidden="true"
                            className="ml-auto size-4 shrink-0"
                          />
                        ) : to.length > 1 && bot.id === to[0] ? (
                          <span className="text-xs text-muted-foreground">
                            {" "}
                            Lead
                          </span>
                        ) : null}
                      </Button>
                      {shared ? null : (
                        <Button
                          variant="ghost"
                          size="icon"
                          aria-label={toggle}
                          title={toggle}
                          disabled={!on && to.length >= MAX_MEMBERS}
                          onClick={() => {
                            onChoose(
                              on
                                ? to.filter((id) => id !== bot.id)
                                : [...to, bot.id],
                            );
                            continueSearch();
                          }}
                        >
                          {on ? (
                            <Check
                              aria-hidden="true"
                              className="size-4 text-foreground"
                            />
                          ) : (
                            <Plus aria-hidden="true" className="size-4" />
                          )}
                        </Button>
                      )}
                    </li>
                  );
                })}
              </ul>
            </>
          ) : null}
          {choices("Shared bots", received)}
        </div>
      ) : null}
    </div>
  );

  if (wide) {
    return (
      <div
        ref={root}
        className="flex min-w-0 flex-col gap-2"
        onBlur={onBlur}
        onKeyDown={(event) => {
          if (shown && event.key === "Escape" && !composes(event.nativeEvent)) {
            event.preventDefault();
            close();
          }
        }}
      >
        {editor}
        {children}
      </div>
    );
  }

  const mobileChips = (
    <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1">
      {chips}
    </div>
  );
  return (
    <Dialog
      open={shown}
      onOpenChange={(next) => {
        if (next) show();
        else setOpen(false);
      }}
    >
      <div className="flex min-w-0 items-start gap-1">
        <DialogTrigger asChild>{triggerButton}</DialogTrigger>
        {mobileChips}
        <Button
          variant="ghost"
          size="icon"
          aria-label={SEARCH}
          title={SEARCH}
          aria-haspopup="dialog"
          disabled={disabled}
          onClick={() => {
            focusOnOpen.current = true;
            show();
          }}
        >
          <SearchIcon aria-hidden="true" className="size-4" />
        </Button>
        {profile}
      </div>
      {shown ? (
        <BottomSheetContent
          className="recipient-dialog-height"
          onDismiss={() => {
            setOpen(false);
          }}
          tabIndex={-1}
          onEscapeKeyDown={(event) => {
            if (composes(event)) event.preventDefault();
          }}
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            const content = focusOnOpen.current
              ? search.current
              : event.currentTarget;
            focusOnOpen.current = false;
            if (content instanceof HTMLElement)
              content.focus({ preventScroll: true });
          }}
        >
          <div className="relative grid h-12 shrink-0 place-items-center">
            <DialogTitle className="text-lg font-semibold">
              Recipients
            </DialogTitle>
            <DialogClose asChild>
              <Button
                variant="ghost"
                size="icon"
                aria-label="Close"
                title="Close"
                className="absolute right-3"
              >
                <XIcon aria-hidden="true" className="size-4" />
              </Button>
            </DialogClose>
          </div>
          <DialogDescription className="sr-only">
            Choose bots for a private chat, or select friends and bring one of
            your bots.
          </DialogDescription>
          <div
            className="
              flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto
              overscroll-contain px-3
            "
          >
            {empty ? null : (
              <div
                className="
                  flex max-h-24 shrink-0 items-start gap-2 overflow-y-auto p-1
                "
              >
                <span
                  className="
                    flex min-h-8 items-center text-muted-foreground
                    pointer-coarse:min-h-11
                  "
                >
                  To
                </span>
                {mobileChips}
              </div>
            )}
            {editor}
            {children}
          </div>
        </BottomSheetContent>
      ) : (
        children
      )}
    </Dialog>
  );
}
