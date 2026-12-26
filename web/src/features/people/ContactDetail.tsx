import { Ban, Ellipsis, MessageCircle, UserMinus } from "lucide-react";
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
import { reveal } from "../chat/text";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { BotAccess } from "./BotAccess";
import { PersonHeading } from "./ProfileAvatar";
import type { Contact, PeopleApi, SocialAction } from "./types";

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
                  ? `Block @${contact.username}?`
                  : `Remove @${contact.username} as a friend?`}
              </DialogTitle>
              <DialogDescription>
                {friend
                  ? "You’ll stop sharing bots with each other. Chats you’re both in will close, but past messages will stay visible."
                  : "This cancels the friend request."}
                {confirm === "block"
                  ? " They won’t be able to send you friend requests."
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

function FriendBots({
  api,
  contact,
  bots,
  ask,
}: Omit<Props, "done"> & {
  readonly ask: (remote: number, sending: number | null) => void;
}) {
  const audience = useId();
  const [sender, setSender] = useState<number | null>(null);
  const names = useMemo(() => botNames(contact.bots), [contact.bots]);
  const mine = useMemo(() => botNames(bots), [bots]);
  const grants = new Map(contact.sharing.map((grant) => [grant.bot_id, grant]));
  const available = bots.flatMap(({ id, name }) => {
    const grant = grants.get(id);
    return grant ? [{ id, name, grant, label: mine.get(id) ?? name }] : [];
  });
  const canDelegate =
    available.length > 0 && contact.bots.some((bot) => bot.allow_bots);
  // A revoked sender must not silently turn a delegated question into my own.
  const missing =
    sender !== null &&
    (!canDelegate || !available.some(({ id }) => id === sender));
  return (
    <>
      {contact.bots.length > 0 ? (
        <SettingsSection title={`Bots shared by @${contact.username}`}>
          <SettingsGroup layout="list">
            {canDelegate || missing ? (
              <div className="flex flex-wrap items-center gap-2 px-1 text-sm">
                <span className="font-medium">Ask as</span>
                <SettingsSelect
                  aria-label="Ask as"
                  disabled={api.busy}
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
            <p
              id={audience}
              className="px-1 text-sm wrap-anywhere text-muted-foreground"
            >
              {sender === null
                ? `Chat 1:1 with the bot using @${contact.username}’s AI. If you confirm a follow-up, @${contact.username} sees that question, not the chat.`
                : `Asking through your bot opens a shared chat. You and @${contact.username} can read every message.`}
            </p>
            {contact.bots.map(({ id, name, allow_bots }) => {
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
                  aria-describedby={audience}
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
            })}
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      <BotAccess api={api} contact={contact} available={available} />
    </>
  );
}

export function ContactDetail({ api, contact, bots, done }: Props) {
  const { id: user, relation } = contact;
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
          <Button
            className="rounded-full px-6"
            disabled={api.busy}
            onClick={() => {
              chat(null, null);
            }}
          >
            <MessageCircle aria-hidden="true" className="size-4" /> Message
          </Button>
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
        <FriendBots api={api} contact={contact} bots={bots} ask={chat} />
      ) : null}
    </>
  );
}
