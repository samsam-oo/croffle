import { Check, ChevronDown, Plus, SearchIcon, XIcon } from "lucide-react";
import { useId, useState, type KeyboardEvent, type ReactNode } from "react";

import { moveInList, useFloatingList } from "../ai/floatingList";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { ProfileAvatar } from "../people/ProfileAvatar";
import { searchKey } from "../roster/TreeDialogModel";
import {
  BottomSheetContent,
  Button,
  cn,
  Dialog,
  DialogClose,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
  Input,
} from "../../ui";
import { PlainText } from "./PlainText";
import {
  MAX_FRIENDS,
  namesOf,
  type FriendRecipient,
  type Recipients,
} from "./recipients";

/** Avatars the button shows at most; the names say the rest. */
const SHOWN_AVATARS = 3;

function recipientName({ friend, bot, label }: FriendRecipient): string {
  return bot === null
    ? `${label} (@${friend.username})`
    : `${label} (bot of @${friend.username})`;
}

/**
 * The name picks just this recipient. The separate toggle keeps the list
 * open to choose a group.
 */
function Choice({
  label,
  detail,
  media,
  pressed,
  onPick,
  toggle,
  disabled,
  onToggle,
}: {
  readonly label: string;
  readonly detail?: string | undefined;
  readonly media: ReactNode;
  readonly pressed: boolean;
  readonly onPick: () => void;
  readonly toggle: string;
  readonly disabled: boolean;
  readonly onToggle: (() => void) | undefined;
}) {
  return (
    <li className="flex items-center gap-1">
      <Button
        variant="ghost"
        size="md"
        aria-pressed={pressed}
        onClick={onPick}
        className="
          min-w-0 flex-1 justify-start gap-3 px-2 py-1 text-left font-normal
          whitespace-normal text-foreground
          aria-pressed:bg-transparent aria-pressed:text-foreground
          aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
          aria-pressed:active:bg-secondary
        "
      >
        {media}
        <span className="flex min-w-0 flex-1 flex-col items-start wrap-anywhere">
          <bdi className={cn(pressed && "font-medium")}>
            <PlainText text={label} strict />
          </bdi>
          {detail === undefined ? null : (
            <>
              {" "}
              <span className="text-xs text-muted-foreground">{detail}</span>
            </>
          )}
        </span>
      </Button>
      {onToggle === undefined ? null : (
        <Button
          variant="ghost"
          size="icon"
          aria-label={toggle}
          title={toggle}
          disabled={disabled}
          onClick={onToggle}
        >
          {pressed ? (
            <Check aria-hidden="true" className="size-4 text-foreground" />
          ) : (
            <Plus aria-hidden="true" className="size-4" />
          )}
        </Button>
      )}
    </li>
  );
}

function FriendChoice({
  choice,
  selected,
  onPick,
  onSelect,
}: {
  readonly choice: FriendRecipient;
  readonly selected: readonly FriendRecipient[];
  readonly onPick: () => void;
  readonly onSelect: (next: readonly FriendRecipient[]) => void;
}) {
  const { friend, bot, label } = choice;
  const current = selected.find((entry) => entry.friend.id === friend.id);
  const on = current?.key === choice.key;
  const action = on ? "Remove" : current ? "Switch to" : "Add";
  return (
    <Choice
      label={label}
      detail={
        bot === null ? `@${friend.username}` : `Bot · @${friend.username}`
      }
      media={
        bot === null ? (
          <ProfileAvatar name={friend.name} avatar={friend.avatar} />
        ) : (
          <BotAvatar name={bot.name} />
        )
      }
      pressed={on}
      onPick={onPick}
      toggle={`${action} ${recipientName(choice)}`}
      disabled={current === undefined && selected.length >= MAX_FRIENDS}
      onToggle={() => {
        if (on) {
          onSelect(selected.filter((item) => item !== current));
        } else if (current === undefined) {
          onSelect([...selected, choice]);
        } else {
          // A different bot from the same account replaces the old one.
          onSelect(selected.map((item) => (item === current ? choice : item)));
        }
      }}
    />
  );
}

/**
 * Who a new chat is to: a button naming them, whose list floats over it,
 * clear of the message field and its controls, while it fits there.
 * A press on a bot makes it the one recipient and closes the list; the
 * button at the end of its row adds it to the ones already chosen, or takes
 * it out, and keeps the list open. Local bots and friends are separate
 * audiences: bringing your own bot into a shared chat takes another choice.
 */
export function RecipientPicker({
  bots,
  labels,
  to,
  friends,
  selected,
  disabled,
  onChoose,
  onSelect,
  wide,
}: {
  readonly bots: readonly Bot[];
  /** Each bot's name, told apart from others of the same name. */
  readonly labels: ReadonlyMap<number, string>;
  readonly to: Recipients;
  readonly friends: readonly FriendRecipient[];
  readonly selected: readonly FriendRecipient[];
  readonly disabled: boolean;
  readonly onChoose: (to: Recipients) => void;
  readonly onSelect: (next: readonly FriendRecipient[]) => void;
  readonly wide: boolean;
}) {
  const listId = useId();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const shown = open && !disabled;
  const floatingShown = shown && wide;
  const { root, trigger, list, attributes, close, onKeyDown, onBlur } =
    useFloatingList<HTMLDivElement>(floatingShown, setOpen, "above");

  const shared = selected.length > 0;
  const names = shared
    ? selected.map(recipientName).join(", ")
    : to.length > 0
      ? namesOf(to, labels)
      : "Choose recipients";
  const several = to.length > 1;
  const full = to.length >= MAX_MEMBERS;
  const key = searchKey(query);
  const matches =
    !shown || key === ""
      ? bots
      : bots.filter((bot) =>
          searchKey(labels.get(bot.id) ?? bot.name).includes(key),
        );
  const people =
    !shown || key === ""
      ? friends
      : friends.filter(({ label, friend }) => {
          const text = `${label} @${friend.username} ${friend.name}`;
          return searchKey(text).includes(key);
        });
  const search = friends.length > 0 ? "Search friends and bots" : "Search bots";
  const closeList = () => {
    if (wide) close();
    else setOpen(false);
  };
  const pick = (id: number) => {
    closeList();
    onChoose([id]);
  };
  const pickFriend = (choice: FriendRecipient) => {
    closeList();
    onSelect([choice]);
  };
  const inSearch = (event: KeyboardEvent<HTMLInputElement>) => {
    // The caret's keys stay in the field; the arrows walk the list.
    if (event.key === "Home" || event.key === "End") {
      event.stopPropagation();
      return;
    }
    if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
    event.preventDefault();
    if (key === "") return;
    if (matches[0] !== undefined) pick(matches[0].id);
    else if (people[0] !== undefined) pickFriend(people[0]);
  };

  const triggerButton = (
    <Button
      ref={trigger}
      variant="ghost"
      title={names}
      aria-expanded={shown}
      aria-controls={shown ? listId : undefined}
      disabled={disabled}
      onClick={
        wide
          ? () => {
              if (shown) closeList();
              else {
                setQuery("");
                setOpen(true);
              }
            }
          : undefined
      }
      className="
        max-w-full min-w-0 shrink self-start px-2 text-base text-foreground
      "
    >
      <span className="shrink-0 font-normal text-muted-foreground">To</span>
      {/* Parts the words of the button's name; a flex row shows no space. */}{" "}
      <span className="flex shrink-0 -space-x-2">
        {selected.slice(0, SHOWN_AVATARS).map(({ key, friend, bot }) => (
          <span key={key} className="flex rounded-full ring-2 ring-background">
            {bot === null ? (
              <ProfileAvatar
                name={friend.name}
                avatar={friend.avatar}
                size="sm"
              />
            ) : (
              <BotAvatar name={bot.name} size="sm" />
            )}
          </span>
        ))}
        {to.slice(0, SHOWN_AVATARS).map((id) => (
          <span key={id} className="flex rounded-full ring-2 ring-background">
            <BotAvatar
              name={bots.find((bot) => bot.id === id)?.name ?? ""}
              size="sm"
            />
          </span>
        ))}
      </span>
      <span className="min-w-0 truncate">
        <PlainText text={names} strict />
      </span>
      <ChevronDown
        aria-hidden="true"
        className={cn(
          `
            size-4 shrink-0 text-muted-foreground transition-transform
            duration-150 ease-standard
          `,
          shown && "rotate-180",
        )}
      />
    </Button>
  );

  const listContent = shown ? (
    <>
      <div
        className={cn(
          "relative flex shrink-0 items-center",
          wide ? "p-1" : "px-1 py-1",
        )}
      >
        <SearchIcon
          aria-hidden="true"
          className="
            pointer-events-none absolute left-4 size-4 text-muted-foreground
          "
        />
        <Input
          type="search"
          aria-label={search}
          placeholder={search}
          autoComplete="off"
          spellCheck={false}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
          onKeyDown={inSearch}
          className="pl-10"
        />
      </div>
      <div
        className={cn(
          "min-h-0 flex-1",
          !wide && "overflow-y-auto overscroll-contain",
        )}
      >
        {matches.length === 0 && people.length === 0 ? (
          <p
            role="status"
            className="px-2 py-4 text-center text-sm text-muted-foreground"
          >
            {friends.length > 0
              ? "No matching friends or bots"
              : "No matching bots"}
          </p>
        ) : null}
        {matches.length > 0 ? (
          <>
            {friends.length > 0 ? (
              <p className="px-2 py-1 text-xs text-muted-foreground">
                My bots · Private chat
              </p>
            ) : null}
            <ul aria-label="Bots" className="flex flex-col">
              {matches.map((bot) => {
                const label = labels.get(bot.id) ?? bot.name;
                const on = to.includes(bot.id);
                return (
                  <Choice
                    key={bot.id}
                    label={label}
                    detail={several && bot.id === to[0] ? "Lead" : undefined}
                    media={<BotAvatar name={bot.name} />}
                    pressed={on}
                    onPick={() => {
                      pick(bot.id);
                    }}
                    toggle={`${on ? "Remove" : "Add"} ${label}`}
                    disabled={on ? !several : full}
                    onToggle={
                      shared
                        ? undefined
                        : () => {
                            onChoose(
                              on
                                ? to.filter((id) => id !== bot.id)
                                : [...to, bot.id],
                            );
                          }
                    }
                  />
                );
              })}
            </ul>
          </>
        ) : null}
        {people.length > 0 ? (
          <>
            <p className="px-2 py-1 text-xs text-muted-foreground">
              Friends and shared bots
            </p>
            <ul aria-label="Friends and shared bots" className="flex flex-col">
              {people.map((choice) => (
                <FriendChoice
                  key={choice.key}
                  choice={choice}
                  selected={selected}
                  onPick={() => {
                    pickFriend(choice);
                  }}
                  onSelect={onSelect}
                />
              ))}
            </ul>
          </>
        ) : null}
      </div>
    </>
  ) : null;

  const listElement = floatingShown ? (
    <div
      {...attributes}
      ref={list}
      id={listId}
      role="group"
      aria-label="Recipients"
      tabIndex={-1}
      className="
        step-popover z-overlay flex recipients-width animate-pop-in flex-col
        gap-1 overflow-y-auto overscroll-contain rounded-xl bg-surface-raised
        p-1 text-foreground
        focus-visible:outline-none
      "
    >
      {listContent}
    </div>
  ) : null;

  if (wide) {
    return (
      <div
        ref={root}
        className="relative flex w-full min-w-0"
        onKeyDown={onKeyDown}
        onBlur={onBlur}
      >
        {triggerButton}
        {listElement}
      </div>
    );
  }

  return (
    <Dialog
      open={shown}
      onOpenChange={(next) => {
        if (next) setQuery("");
        setOpen(next);
      }}
    >
      <DialogTrigger asChild>{triggerButton}</DialogTrigger>
      {shown ? (
        <BottomSheetContent
          className="recipient-dialog-height"
          onDismiss={() => {
            setOpen(false);
          }}
          tabIndex={-1}
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            const content = event.currentTarget;
            if (content instanceof HTMLElement) {
              content.focus({ preventScroll: true });
            }
          }}
          onKeyDown={(event) => {
            moveInList(event, list.current);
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
            Choose a name to make it this chat's only recipient, or use the add
            and remove buttons to choose a group.
          </DialogDescription>
          <div
            ref={list}
            id={listId}
            role="group"
            aria-label="Recipients"
            className="flex min-h-0 flex-1 flex-col gap-1 px-3"
          >
            {listContent}
          </div>
        </BottomSheetContent>
      ) : null}
    </Dialog>
  );
}
