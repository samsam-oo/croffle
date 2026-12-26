import {
  Ban,
  ChevronRight,
  Ellipsis,
  MessageCircle,
  Share2,
  UserMinus,
} from "lucide-react";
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
import type { Bot } from "../connection";
import { PersonHeading } from "./ProfileAvatar";
import { botNames } from "./ShareBots";
import type { Contact, PeopleApi, SocialAction } from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly contact: Contact;
  readonly bots: readonly Bot[];
  readonly share: () => void;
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

function FriendBots({
  api,
  contact,
  bots,
  share,
  ask,
}: Omit<Props, "done"> & {
  readonly ask: (remote: number, sending: number | null) => void;
}) {
  const audience = useId();
  const [sender, setSender] = useState<number | null>(null);
  const names = useMemo(() => botNames(contact.bots), [contact.bots]);
  const mine = useMemo(() => botNames(bots), [bots]);
  const grants = new Map(contact.sharing.map((grant) => [grant.bot_id, grant]));
  const available = bots.filter(({ id }) => grants.has(id));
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
            <p
              id={audience}
              className="px-1 text-sm wrap-anywhere text-muted-foreground"
            >
              You and @{contact.username} can see every question and reply in
              these chats.
            </p>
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
                      ? available.map(({ id, name }) => ({
                          value: id,
                          label: mine.get(id) ?? name,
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
            {contact.bots.map(({ id, name, allow_bots }) => {
              const label = names.get(id) ?? name;
              const permission = `${audience}-${String(id)}`;
              return (
                <Button
                  key={id}
                  variant="ghost"
                  className="
                    w-full gap-3 rounded-xl px-1 py-2 text-left
                    whitespace-normal text-foreground
                  "
                  aria-label={`Ask ${label}`}
                  aria-describedby={`${audience} ${permission}`}
                  disabled={
                    api.busy || missing || (sender !== null && !allow_bots)
                  }
                  onClick={() => {
                    ask(id, sender);
                  }}
                >
                  <BotAvatar name={name} size="lg" />
                  <span
                    className="
                      flex min-w-0 flex-1 flex-col gap-0.5 wrap-anywhere
                    "
                  >
                    <bdi className="text-base">{label}</bdi>
                    <span
                      id={permission}
                      className="font-normal text-muted-foreground"
                    >
                      {allow_bots
                        ? "You or a bot you share can ask"
                        : "Only you can ask"}
                    </span>
                  </span>
                  <span
                    className="
                      shrink-0 rounded-full bg-secondary px-3 py-1
                      text-secondary-foreground
                    "
                  >
                    Ask
                  </span>
                </Button>
              );
            })}
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      {bots.length > 0 ? (
        <div className="flex flex-col gap-1 pt-2">
          <Button
            variant="ghost"
            className="
              w-full gap-3 rounded-xl px-1 py-2 text-left text-foreground
            "
            disabled={api.busy}
            onClick={share}
          >
            <Share2 aria-hidden="true" className="size-5" />
            <span className="flex-1 text-base font-semibold">
              Share my bots
            </span>
            <ChevronRight
              aria-hidden="true"
              className="size-5 text-muted-foreground"
            />
          </Button>
          {available.length > 0 ? (
            <ul className="flex flex-col gap-2 px-1">
              {available.map(({ id, name }) => (
                <li key={id} className="flex items-center gap-3">
                  <BotAvatar name={name} />
                  <span className="flex min-w-0 flex-col wrap-anywhere">
                    <bdi className="font-medium">{mine.get(id)}</bdi>
                    <span className="text-sm text-muted-foreground">
                      {grants.get(id)?.allow_bots
                        ? `@${contact.username} and their bots can ask`
                        : `@${contact.username} can ask, but not their bots`}
                    </span>
                  </span>
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      ) : null}
    </>
  );
}

export function ContactDetail({ api, contact, bots, share, done }: Props) {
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
        <FriendBots
          api={api}
          contact={contact}
          bots={bots}
          share={share}
          ask={chat}
        />
      ) : null}
    </>
  );
}
