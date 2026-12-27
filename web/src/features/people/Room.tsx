import {
  Bot as BotIcon,
  ChevronDown,
  ChevronRight,
  Copy,
  LockKeyhole,
} from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";

import { Button, cn, Input } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { ChatDetails, useChatDetails } from "../chat/ChatDetails";
import { PlainText } from "../chat/PlainText";
import type { Bot } from "../connection";
import { handle } from "./address";
import { Conversation } from "./Conversation";
import { ExpandPicker } from "./ExpandPicker";
import { Inbox, pendingForBot } from "./Inbox";
import { ProfileAvatar } from "./ProfileAvatar";
import {
  roomBotLabel,
  roomParticipants,
  type RoomParticipant,
} from "./roomMentions";
import { ThreadAvatar } from "./ThreadAvatar";
import type { SharedThread } from "./threads";
import {
  activeMembers,
  isDirectReview,
  memberLabel,
  roomBots,
  type PeopleApi,
  type RoomProps,
  type Submit,
} from "./types";

type Controls = Pick<RoomProps, "local" | "busy"> & { readonly submit: Submit };

function Members({
  local,
  thread,
}: Pick<Controls, "local"> & { readonly thread: SharedThread }) {
  const { host, status } = local.room;
  const members = activeMembers(local.room.members);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-baseline gap-x-2">
        <h3 className="font-semibold">Members</h3>
        <span className="text-sm text-muted-foreground">
          {status === "open"
            ? `${String(members.length)} of 8`
            : status === "active"
              ? "Everyone here can read the full history"
              : "Chat history"}
        </span>
      </div>
      <ul aria-label="Members" className="divide-y divide-border/60">
        {members.map((member) => {
          const peer = thread.peers?.find((peer) => peer.id === member.id);
          return (
            <li key={member.id} className="flex items-start gap-3 py-3">
              <ProfileAvatar name={member.name} avatar={peer?.avatar ?? ""} />
              <div className="min-w-0 flex-1 wrap-anywhere">
                <div className="flex flex-wrap items-baseline gap-x-2">
                  <bdi className="font-medium">
                    <PlainText
                      text={memberLabel(member, local.room.members)}
                      strict
                    />
                  </bdi>
                  {peer?.username ? (
                    <bdi dir="ltr" className="text-sm text-muted-foreground">
                      {handle(peer.username)}
                    </bdi>
                  ) : null}
                  {member.id === local.me ? (
                    <span className="text-xs text-muted-foreground">You</span>
                  ) : null}
                  {!local.local && member.id === host ? (
                    <span className="text-xs text-muted-foreground">Host</span>
                  ) : null}
                </div>
                {roomBots(member).map((bot) => (
                  <p
                    key={bot.id ?? "single"}
                    className="
                      mt-2 flex flex-wrap items-center gap-x-2 text-sm
                      text-muted-foreground
                    "
                  >
                    <BotIcon aria-hidden="true" className="size-4 shrink-0" />
                    <span className="sr-only">Bot</span>
                    <bdi className="min-w-0 font-medium text-foreground">
                      <PlainText
                        text={roomBotLabel(
                          local.room.members,
                          member.id,
                          bot.id,
                        )}
                        strict
                      />
                    </bdi>
                    {status !== "closed" ? (
                      <span className="text-xs">
                        Answers{" "}
                        {!local.local
                          ? bot.allow_bots
                            ? "people and bots"
                            : "people only"
                          : member.id === local.me
                            ? "everyone here"
                            : bot.allow_bots
                              ? "you and your bots"
                              : "you, not your bots"}
                      </span>
                    ) : null}
                  </p>
                ))}
              </div>
            </li>
          );
        })}
      </ul>
      {members.length !== local.room.members.length ? (
        <p className="text-sm wrap-anywhere text-muted-foreground">
          Left the chat:{" "}
          <bdi>
            <PlainText
              text={local.room.members
                .filter((member) => member.left_after !== undefined)
                .map((member) => memberLabel(member, local.room.members))
                .join(", ")}
              strict
            />
          </bdi>
        </p>
      ) : null}
    </div>
  );
}

function Invitation({ local, busy, submit }: Controls) {
  const [code, setCode] = useState("");
  const [notice, setNotice] = useState("");
  const field = useRef<HTMLInputElement>(null);
  return (
    <div className="flex flex-col items-start gap-2">
      <p>Share privately · One use · 10 minutes</p>
      {code !== "" ? (
        <>
          <Input
            ref={field}
            aria-label="One-use invite"
            readOnly
            value={code}
            autoComplete="off"
            spellCheck={false}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
          <Button
            onClick={() => {
              const manual = () => {
                field.current?.select();
                setNotice("Copy the selected invite manually.");
              };
              if ("clipboard" in navigator) {
                navigator.clipboard.writeText(code).then(() => {
                  setNotice("Invite copied.");
                }, manual);
              } else manual();
            }}
          >
            <Copy aria-hidden="true" className="size-4" /> Copy invite
          </Button>
          <p role="status" className="text-sm text-muted-foreground">
            {notice}
          </p>
        </>
      ) : null}
      <Button
        disabled={busy}
        variant={code === "" ? "default" : "secondary"}
        onClick={() => {
          submit({ op: "invite", room: local.room.id }, ({ code }) => {
            if (code !== undefined) setCode(code);
            setNotice("");
          });
        }}
      >
        {code === "" ? "Create invite" : "Create another invite"}
      </Button>
    </div>
  );
}

function Lobby({
  thread,
  ...props
}: Controls & { readonly thread: SharedThread }) {
  const { local, busy, submit } = props;
  const { room } = local;
  const host = room.host === local.me;
  return (
    <>
      <p className="text-muted-foreground">
        {host
          ? "Starting locks membership and ends all invites."
          : "Waiting for the host to start. Others can still join."}
      </p>
      {host && room.members.length < 8 ? <Invitation {...props} /> : null}
      <Members local={local} thread={thread} />
      {host ? (
        <Button
          className="self-start"
          disabled={busy || room.members.length < 2}
          onClick={() => {
            submit({ op: "start", room: room.id });
          }}
        >
          Start room
        </Button>
      ) : null}
    </>
  );
}

function DirectDetails({
  bots,
}: {
  readonly bots: readonly RoomParticipant[];
}) {
  return (
    <div className="flex flex-col gap-2 text-sm wrap-anywhere">
      {bots.length > 0 ? (
        <ul aria-label="Bots in this chat" className="flex flex-col gap-3">
          {bots.map(({ key, label }) => (
            <li key={key} className="flex min-w-0 items-center gap-2">
              <BotAvatar name={label} size="sm" />
              <bdi className="font-medium">
                <PlainText text={label} strict />
              </bdi>
            </li>
          ))}
        </ul>
      ) : null}
      <p className="text-muted-foreground">
        {bots.length > 1 ? "Each bot sees only its own exchanges. " : null}
        The owner’s AI processes messages, but the owner sees only questions you
        approve.
      </p>
    </div>
  );
}

function CloseRoom({
  local,
  busy,
  submit,
  group = false,
}: Controls & { readonly group?: boolean }) {
  const [confirm, setConfirm] = useState(false);
  const host = local.room.host === local.me;
  const direct = local.room.direct;
  const action = direct
    ? "Close chat"
    : !local.local
      ? "Close for everyone"
      : group
        ? "Leave chat"
        : "Close for both";
  return confirm ? (
    <div className="flex flex-col gap-3 text-sm">
      <p>
        {direct
          ? "Close this chat? Past messages stay readable."
          : !local.local
            ? "Close for everyone? Messaging and bot access end here. Past copies remain."
            : group
              ? "Leave this chat? You and your bots will leave. Others can keep chatting. You can still read earlier messages."
              : "Leaving closes this chat for both of you. Earlier messages stay readable."}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => {
            setConfirm(false);
          }}
        >
          Cancel
        </Button>
        <Button
          variant="destructive"
          disabled={busy}
          onClick={() => {
            submit({ op: "close", room: local.room.id });
          }}
        >
          {action}
        </Button>
      </div>
    </div>
  ) : (
    <Button
      className="self-start text-destructive"
      variant="ghost"
      disabled={busy}
      onClick={() => {
        setConfirm(true);
      }}
    >
      {direct
        ? "Close chat"
        : local.local
          ? "Leave chat"
          : host
            ? "Close room"
            : "Leave room"}
    </Button>
  );
}

export function Room({
  api,
  bots: available,
  thread,
  navigation,
  notifications,
  notice,
  posting = false,
  inbox: review,
  onReview,
  request,
  message,
  submit,
  ...props
}: RoomProps & {
  readonly api: PeopleApi | null;
  readonly bots: readonly Bot[];
  readonly thread: SharedThread;
  readonly navigation?: ReactNode;
  readonly notifications?: ReactNode;
  readonly notice?: ReactNode;
  readonly posting?: boolean;
  readonly inbox: boolean;
  readonly onReview: (open: boolean) => void;
  readonly request?: string | null;
  readonly message?: string | null;
  readonly submit: Submit;
}) {
  const { local, pending, busy } = props;
  const { room } = local;
  const details = useChatDetails();
  const title = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const reviewId = useId();
  const controls = { local, busy, submit };
  const members = activeMembers(room.members);
  const active = room.status === "active";
  const owner = active ? members.find(({ id }) => id === local.me) : undefined;
  const requests = pending.reduce(
    (count, item) => (pendingForBot(local, item) ? count + 1 : count),
    0,
  );
  const reviewing = review && requests > 0;
  const people = members.length;
  const participants = roomParticipants(room.members);
  const bots = participants.length;
  const counts = people > 2 || bots > 0;
  const name = (
    <bdi id={titleId} className="truncate text-lg font-semibold">
      <PlainText text={thread.title} strict />
    </bdi>
  );

  return (
    <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
      <div
        className="contents"
        inert={details.open}
        aria-hidden={details.open || undefined}
      >
        <header
          className="
            flex shrink-0 items-center
            max-lg:pane-header
            lg:gap-3 lg:titlebar-pt-3 lg:pr-6 lg:pb-3 lg:pl-5
          "
        >
          {navigation}
          <h2 aria-labelledby={titleId} className="min-w-0 flex-1">
            {room.status === "open" ? (
              <span className="flex min-h-10 items-center gap-2">
                <ThreadAvatar thread={thread} large />
                {name}
              </span>
            ) : (
              <Button
                ref={title}
                variant="ghost"
                className="
                  -mx-1 max-w-full gap-2 rounded-xl px-1 text-left
                  text-foreground
                  sm:gap-3
                "
                onClick={details.show}
              >
                <ThreadAvatar thread={thread} large />
                <span className="flex min-w-0 flex-col">
                  <span className="flex items-center gap-1">
                    {name}
                    <ChevronRight
                      aria-hidden="true"
                      className="size-4 shrink-0 text-muted-foreground"
                    />
                  </span>
                  {thread.directOwner !== undefined ? (
                    <span
                      className="
                        truncate text-xs font-normal text-muted-foreground
                      "
                    >
                      Private · {bots > 1 ? `${String(bots)} bots · ` : null}
                      Shared by{" "}
                      <bdi>
                        <PlainText text={thread.directOwner} strict />
                      </bdi>
                    </span>
                  ) : counts ? (
                    <span
                      className="
                        truncate text-xs font-normal text-muted-foreground
                      "
                    >
                      {people} {people === 1 ? "person" : "people"}
                      {bots > 0
                        ? ` · ${String(bots)} ${bots === 1 ? "bot" : "bots"}`
                        : null}
                    </span>
                  ) : null}
                </span>
                <span className="sr-only">Chat details</span>
              </Button>
            )}
          </h2>
          {active && local.local && owner && !isDirectReview(local) && api ? (
            <ExpandPicker
              key={room.id}
              api={api}
              local={local}
              bots={available}
              blocked={(busy || api.busy) && !posting}
            />
          ) : null}
          {notifications}
        </header>
        {!details.open ? notice : null}
        {room.status === "open" ? (
          <div
            className="
              mx-auto flex min-h-0 w-full thread-width flex-1 flex-col gap-4
              overflow-y-auto overscroll-contain px-3 pt-2 pb-4
              sm:px-6
            "
          >
            <Lobby {...controls} thread={thread} />
            <CloseRoom {...controls} />
          </div>
        ) : (
          <>
            {requests > 0 ? (
              <div
                className="
                  mx-auto flex w-full thread-width shrink-0 px-3
                  sm:px-6
                "
              >
                <Button
                  variant="ghost"
                  size="sm"
                  className="gap-2 text-sm text-foreground"
                  aria-expanded={reviewing}
                  aria-controls={reviewing ? reviewId : undefined}
                  onClick={() => {
                    onReview(!reviewing);
                  }}
                >
                  <LockKeyhole
                    aria-hidden="true"
                    className="size-4 text-waiting"
                  />
                  Private requests ({requests})
                  <ChevronDown
                    aria-hidden="true"
                    className={cn(
                      "size-4 text-muted-foreground",
                      reviewing && "rotate-180",
                    )}
                  />
                </Button>
              </div>
            ) : null}
            <Conversation
              {...props}
              message={message ?? null}
              panelLabel={reviewing ? "Private requests" : undefined}
            >
              {reviewing ? (
                <div id={reviewId} className="py-2">
                  <Inbox {...props} request={request ?? null} />
                </div>
              ) : null}
            </Conversation>
          </>
        )}
      </div>
      {details.open ? (
        <ChatDetails
          title={thread.title}
          onBack={details.close}
          returnFocus={title}
        >
          {room.direct ? (
            <DirectDetails bots={participants} />
          ) : (
            <Members local={local} thread={thread} />
          )}
          {notice}
          {owner ? (
            <div className="flex flex-col border-t border-border pt-4">
              <CloseRoom key={people} {...controls} group={people > 2} />
            </div>
          ) : null}
        </ChatDetails>
      ) : null}
    </div>
  );
}
