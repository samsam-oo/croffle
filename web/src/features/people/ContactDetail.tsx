import { Ban, Check, Ellipsis, MessageCircle, UserMinus } from "lucide-react";
import { useId, useMemo, useRef, useState } from "react";

import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  SettingsGroup,
  SettingsSection,
  SettingsSelect,
  Tooltip,
  useQuickActions,
  type QuickAction,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PickerChoice, PickerFrame, usePickerSearch } from "../chat/Picker";
import { reveal } from "../chat/text";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { searchKey } from "../roster/TreeDialogModel";
import { useWide } from "../shell/useWide";
import { handle } from "./address";
import { BotAccess, type Shared } from "./BotAccess";
import { PersonHeading } from "./ProfileAvatar";
import {
  MAX_ROOM_BOTS,
  type Contact,
  type PeopleApi,
  type SocialAction,
} from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly contact: Contact;
  readonly bots: readonly Bot[];
  readonly done: () => void;
}

function MoreActions({
  contact,
  disabled,
  onConfirm,
}: {
  readonly contact: Contact;
  readonly disabled: boolean;
  readonly onConfirm: (op: "remove" | "block") => void;
}) {
  const { open, menu } = useQuickActions();
  const trigger = useRef<HTMLButtonElement>(null);
  const [confirm, setConfirm] = useState<"remove" | "block" | null>(null);
  const friend = contact.relation === "friend";
  function actions() {
    const items: QuickAction[] = [];
    if (friend) {
      items.push({
        label: "Remove friend",
        icon: UserMinus,
        onSelect: () => {
          setConfirm("remove");
        },
      });
    }
    items.push({
      label: "Block",
      icon: Ban,
      onSelect: () => {
        setConfirm("block");
      },
    });
    return items;
  }
  return (
    <>
      <Tooltip label="More actions">
        {(props) => (
          <Button
            {...props}
            ref={trigger}
            variant="ghost"
            size="icon"
            aria-haspopup="menu"
            disabled={disabled}
            onClick={(event) => {
              open(event, actions);
            }}
          >
            <Ellipsis aria-hidden="true" className="size-5" />
          </Button>
        )}
      </Tooltip>
      {menu}
      <Dialog
        open={confirm !== null}
        onOpenChange={(shown) => {
          if (!shown) setConfirm(null);
        }}
      >
        {confirm === null ? null : (
          <DialogContent
            onCloseAutoFocus={(event) => {
              event.preventDefault();
              trigger.current?.focus({ preventScroll: true });
            }}
          >
            <DialogHeader>
              <DialogTitle>
                {confirm === "block"
                  ? `Block ${handle(contact.username)}?`
                  : `Remove ${handle(contact.username)} as a friend?`}
              </DialogTitle>
              <DialogDescription>
                {friend
                  ? "Bot sharing ends and shared chats close. Past messages stay visible."
                  : "This cancels the friend request."}
                {confirm === "block"
                  ? " They can’t send you friend requests."
                  : null}
              </DialogDescription>
            </DialogHeader>
            <DialogFooter>
              <DialogClose asChild>
                <Button variant="secondary">Cancel</Button>
              </DialogClose>
              <DialogClose asChild>
                <Button
                  disabled={disabled}
                  variant="destructive"
                  onClick={() => {
                    onConfirm(confirm);
                  }}
                >
                  {confirm === "block" ? "Block" : "Remove friend"}
                </Button>
              </DialogClose>
            </DialogFooter>
          </DialogContent>
        )}
      </Dialog>
    </>
  );
}

/** Also used by the sender picker, where labels must be plain strings. */
function botNames(bots: readonly Pick<Bot, "id" | "name">[]) {
  return botLabels(
    bots.map(({ id, name }) => ({
      id,
      name: reveal(name, true)
        .map((part) => (part.hidden ? part.code : part.text))
        .join(""),
    })),
  );
}

type Choice = Omit<Shared, "grant">;

function ShareBots({
  api,
  contact,
  choices,
}: Pick<Props, "api" | "contact"> & { readonly choices: readonly Choice[] }) {
  const wide = useWide();
  const trigger = useRef<HTMLButtonElement>(null);
  const [selected, setSelected] = useState<readonly Choice[] | null>(null);
  const filter = usePickerSearch(wide, selected?.length ?? 0);
  if (selected === null && choices.length === 0) return null;

  // Never silently submit a subset or substitute a newly numbered namesake.
  const sameChoice = (a: Choice, b: Choice) =>
    a.id === b.id && a.name === b.name && a.label === b.label;
  const stale =
    selected?.some((bot) => !choices.some((item) => sameChoice(item, bot))) ??
    false;
  const term = selected ? searchKey(filter.query) : "";
  const matches =
    filter.selectedOnly && selected
      ? selected
      : !term
        ? choices
        : choices.filter(({ label }) => searchKey(label).includes(term));
  const hidden =
    !filter.selectedOnly && (term || stale)
      ? selected?.filter(
          (bot) => !matches.some((item) => sameChoice(item, bot)),
        )
      : null;
  function cancel() {
    if (!api.busy) setSelected(null);
  }
  function rows(items: readonly Choice[], selection: readonly Choice[]) {
    return items.map((bot) => {
      const checked = selection.some((item) => sameChoice(item, bot));
      return (
        <PickerChoice
          key={bot.id}
          label={bot.label}
          avatar={<BotAvatar name={bot.name} />}
          checked={checked}
          disabled={
            api.busy || stale || (!checked && selection.length >= MAX_ROOM_BOTS)
          }
          onSelect={() => {
            setSelected(
              checked
                ? selection.filter(({ id }) => id !== bot.id)
                : [...selection, bot],
            );
            if (filter.selectedOnly) filter.continueSearch();
          }}
        />
      );
    });
  }
  async function share(selection: readonly Choice[]) {
    try {
      await api.social({
        op: "grant",
        user: contact.id,
        bot_ids: selection.map(({ id }) => id),
      });
      setSelected((current) => (current === selection ? null : current));
    } catch {
      // The workspace reports the error; keep the selection for review.
    }
  }
  return (
    <>
      {choices.length > 0 ? (
        <Button
          ref={trigger}
          variant="secondary"
          className="rounded-full px-6"
          aria-haspopup="dialog"
          disabled={api.busy}
          onClick={() => {
            filter.searchFor("");
            setSelected([]);
          }}
        >
          Share bots
        </Button>
      ) : null}
      <Dialog
        open={selected !== null}
        onOpenChange={(shown) => {
          if (!shown) cancel();
        }}
      >
        {selected ? (
          <PickerFrame
            title={`Share bots with ${handle(contact.username)}`}
            count={
              <span role="status">
                {selected.length}/{MAX_ROOM_BOTS} selected
              </span>
            }
            description={
              <>
                Only {handle(contact.username)} can ask. Replies use your AI
                quota and may reveal private memory. Stop sharing anytime.
              </>
            }
            group="Bots to share"
            wide={wide}
            disabled={api.busy}
            rowCount={choices.length}
            searchLabel="Search bots"
            filter={filter}
            onBack={cancel}
            trigger={trigger}
            rows={
              <>
                {matches.length > 0 ? (
                  <ul aria-label="My bots">{rows(matches, selected)}</ul>
                ) : (
                  <p
                    role="status"
                    className="
                      px-2 py-4 text-center text-base text-muted-foreground
                    "
                  >
                    {choices.length ? "No matching bots" : "No bots available"}
                  </p>
                )}
                {hidden?.length ? (
                  <>
                    <p className="px-2 py-1 text-base text-muted-foreground">
                      Selected bots
                    </p>
                    <ul aria-label="Selected bots">{rows(hidden, selected)}</ul>
                  </>
                ) : null}
              </>
            }
          >
            <div
              className="
                shrink-0 border-t border-border px-4 py-3
                phone-stage:py-1
                recipient-short:max-lg:py-0
              "
            >
              {stale && !api.busy ? (
                <p role="alert" className="pb-2 text-base text-destructive">
                  Your selection changed. Cancel and choose again.
                </p>
              ) : null}
              <div className="grid grid-cols-2 gap-2">
                <Button
                  className="text-base"
                  variant="secondary"
                  disabled={api.busy}
                  onClick={cancel}
                >
                  Cancel
                </Button>
                <Button
                  className="text-base"
                  disabled={api.busy || stale || selected.length === 0}
                  onClick={() => {
                    void share(selected);
                  }}
                >
                  Share
                </Button>
              </div>
            </div>
          </PickerFrame>
        ) : null}
      </Dialog>
    </>
  );
}

function FriendBots({
  api,
  contact,
  available,
  ask,
}: Pick<Props, "api" | "contact"> & {
  readonly available: readonly Shared[];
  readonly ask: (remote: number, sending: number | null) => void;
}) {
  const audience = useId();
  const [sender, setSender] = useState<number | null>(null);
  const [selected, setSelected] = useState<readonly Choice[] | null>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const names = useMemo(() => botNames(contact.bots), [contact.bots]);
  const multiple = sender === null && contact.bots.length >= 2;
  const canDelegate =
    available.length > 0 && contact.bots.some((bot) => bot.allow_bots);
  // A revoked sender must not silently turn a delegated question into my own.
  const missing =
    sender !== null &&
    (!canDelegate || !available.some(({ id }) => id === sender));
  // A refresh must not shrink the audience or renumber a selected namesake.
  const stale =
    selected !== null &&
    (!multiple ||
      selected.some(
        ({ id, name, label }) =>
          names.get(id) !== label ||
          !contact.bots.some((bot) => bot.id === id && bot.name === name),
      ));
  function askTogether(bots: readonly Choice[]) {
    const bot_ids = bots.map(({ id }) => id).sort((a, b) => a - b);
    // Keep the choices available if the workspace reports a refusal.
    api
      .social({
        op: "chat",
        direct: true,
        title: "",
        members: [{ user: contact.id, bot_id: null, bot_ids }],
        bot_id: null,
      })
      .catch(() => undefined);
  }
  return (
    <>
      {contact.bots.length > 0 || selected !== null ? (
        <SettingsSection
          title={
            sender === null
              ? `Private · ${handle(contact.username)}’s AI`
              : `Bots shared by ${handle(contact.username)}`
          }
        >
          <SettingsGroup layout="list">
            {canDelegate || missing ? (
              <div className="flex flex-wrap items-center gap-2 px-1 text-sm">
                <span className="font-medium">Ask as</span>
                <SettingsSelect
                  aria-label="Ask as"
                  disabled={api.busy || selected !== null}
                  value={sender ?? ""}
                  options={[
                    { value: "", label: "Myself" },
                    ...(canDelegate
                      ? available.map(({ id, label }) => ({
                          value: id,
                          label,
                        }))
                      : []),
                    ...(missing
                      ? [
                          {
                            value: sender,
                            label: "Unavailable",
                            disabled: true,
                          },
                        ]
                      : []),
                  ]}
                  onValueChange={(value) => {
                    setSender(value === "" ? null : Number(value));
                  }}
                />
                {missing ? (
                  <p role="alert" className="text-destructive">
                    Your bot is no longer available. Choose who should ask.
                  </p>
                ) : null}
              </div>
            ) : null}
            {sender !== null ? (
              <p
                id={audience}
                className="px-1 text-sm wrap-anywhere text-muted-foreground"
              >
                You and {handle(contact.username)} can read every message.
              </p>
            ) : null}
            {multiple || selected !== null ? (
              <div
                role="group"
                aria-label="Ask multiple bots"
                className="flex flex-col gap-2"
                onKeyDown={(event) => {
                  if (selected !== null && event.key === "Escape") {
                    event.stopPropagation();
                    setSelected(null);
                    toggle.current?.focus();
                  }
                }}
              >
                <Button
                  ref={toggle}
                  variant="secondary"
                  className="self-start rounded-full"
                  aria-expanded={selected !== null}
                  disabled={api.busy}
                  onClick={() => {
                    setSelected(selected === null ? [] : null);
                  }}
                >
                  {selected === null ? "Ask multiple bots" : "Cancel"}
                </Button>
                {selected !== null ? (
                  <>
                    {stale ? (
                      <p role="alert" className="text-sm text-destructive">
                        The available bots changed. Cancel and choose again.
                      </p>
                    ) : null}
                    <div
                      className="
                        flex max-h-screen flex-col gap-1 overflow-y-auto
                      "
                    >
                      {contact.bots.map(({ id, name }) => {
                        const label = names.get(id) ?? name;
                        const pressed = selected.some((bot) => bot.id === id);
                        return (
                          <Button
                            key={id}
                            variant={pressed ? "secondary" : "ghost"}
                            className="
                              shrink-0 gap-3 text-left whitespace-normal
                            "
                            aria-pressed={pressed}
                            disabled={
                              api.busy ||
                              stale ||
                              (!pressed && selected.length >= MAX_ROOM_BOTS)
                            }
                            onClick={() => {
                              setSelected(
                                pressed
                                  ? selected.filter((bot) => bot.id !== id)
                                  : [...selected, { id, name, label }],
                              );
                            }}
                          >
                            <BotAvatar name={name} />
                            <bdi className="min-w-0 flex-1 wrap-anywhere">
                              {label}
                            </bdi>
                            {pressed ? (
                              <Check aria-hidden="true" className="size-4" />
                            ) : null}
                          </Button>
                        );
                      })}
                    </div>
                    <Button
                      disabled={api.busy || stale || selected.length < 2}
                      onClick={() => {
                        askTogether(selected);
                      }}
                    >
                      {selected.length < 2
                        ? "Start chat"
                        : `Start chat with ${String(selected.length)} bots`}
                    </Button>
                  </>
                ) : null}
              </div>
            ) : null}
            {selected === null
              ? contact.bots.map(({ id, name, allow_bots }) => {
                  const label = names.get(id) ?? name;
                  const restricted = sender !== null && !allow_bots;
                  return (
                    <Button
                      key={id}
                      variant="ghost"
                      className="
                        w-full gap-3 rounded-xl px-1 py-2 text-left
                        whitespace-normal text-foreground
                      "
                      aria-describedby={sender === null ? undefined : audience}
                      disabled={api.busy || missing || restricted}
                      onClick={() => {
                        ask(id, sender);
                      }}
                    >
                      <BotAvatar name={name} size="lg" />
                      <span className="min-w-0 flex-1 text-base wrap-anywhere">
                        Ask <bdi>{label}</bdi>
                      </span>{" "}
                      <span
                        className="
                          shrink-0 rounded-full bg-secondary px-3 py-1
                          text-secondary-foreground
                        "
                      >
                        {restricted
                          ? "Only you can ask"
                          : sender === null
                            ? "1:1"
                            : "Shared chat"}
                      </span>
                    </Button>
                  );
                })
              : null}
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      <BotAccess api={api} contact={contact} available={available} />
    </>
  );
}

export function ContactDetail({ api, contact, bots, done }: Props) {
  const { id: user, relation } = contact;
  const { choices, available } = useMemo(() => {
    const choices: Choice[] = [];
    const available: Shared[] = [];
    if (relation === "friend") {
      const mine = botNames(bots);
      const grants = new Map(
        contact.sharing.map((grant) => [grant.bot_id, grant]),
      );
      for (const { id, name } of bots) {
        const grant = grants.get(id);
        const label = mine.get(id) ?? name;
        if (grant) available.push({ id, name, grant, label });
        else choices.push({ id, name, label });
      }
    }
    return { choices, available };
  }, [bots, contact.sharing, relation]);
  async function act(action: SocialAction) {
    try {
      await api.social(action);
      if (action.op !== "accept" && action.op !== "chat") done();
    } catch {
      // The workspace shows the failure. Destructive actions ask again on retry.
    }
  }
  function chat(remote: number | null, sending: number | null) {
    void act({
      op: "chat",
      title: "",
      members: [{ user, bot_id: remote }],
      bot_id: sending,
      ...(remote !== null && sending === null ? { direct: true } : {}),
    });
  }
  return (
    <>
      <PersonHeading person={contact} />
      <div className="flex flex-wrap items-center justify-center gap-2">
        {relation === "friend" ? (
          <>
            <Button
              className="rounded-full px-6"
              disabled={api.busy}
              onClick={() => {
                chat(null, null);
              }}
            >
              <MessageCircle aria-hidden="true" className="size-4" /> Message
            </Button>
            <ShareBots api={api} contact={contact} choices={choices} />
          </>
        ) : relation === "incoming" ? (
          <>
            <Button
              disabled={api.busy}
              onClick={() => {
                void act({ op: "accept", user });
              }}
            >
              Accept
            </Button>
            <Button
              variant="secondary"
              disabled={api.busy}
              onClick={() => {
                void act({ op: "reject", user });
              }}
            >
              Decline
            </Button>
          </>
        ) : (
          <Button
            variant="secondary"
            disabled={api.busy}
            onClick={() => {
              void act({
                op: relation === "blocked" ? "unblock" : "remove",
                user,
              });
            }}
          >
            {relation === "blocked" ? "Unblock" : "Cancel request"}
          </Button>
        )}
        {relation !== "blocked" ? (
          <MoreActions
            contact={contact}
            disabled={api.busy}
            onConfirm={(op) => {
              void act({ op, user });
            }}
          />
        ) : null}
      </div>
      {relation === "friend" ? (
        <FriendBots
          api={api}
          contact={contact}
          available={available}
          ask={chat}
        />
      ) : null}
    </>
  );
}
