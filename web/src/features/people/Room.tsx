import { ChevronDown, Copy, LockKeyhole, LogOut, Users } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";

import { t, tx, type PlainKey } from "../../i18n";
import { Button, cn, Input, useParked, useQuickActions } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { useBotMenu } from "../bots/useBotMenu";
import {
  ChatDetails,
  DetailList,
  DetailMember,
  useChatDetails,
} from "../chat/ChatDetails";
import { PlainText } from "../chat/PlainText";
import { ChatHeader, HeadingPill } from "../chat/ChatHeader";
import type { Bot } from "../connection";
import { alertsAction } from "../inbox/alertsOpener";
import { useWide } from "../shell/useWide";
import { handle } from "./address";
import { Conversation } from "./Conversation";
import type { RoomDrafts } from "./drafts";
import { ExpandPicker } from "./ExpandPicker";
import { Inbox, pendingForBot } from "./Inbox";
import { ProfileAvatar } from "./ProfileAvatar";
import { chatParticipants, type RoomParticipant } from "./roomMentions";
import { ThreadAvatar } from "./ThreadAvatar";
import type { SharedThread } from "./threads";
import {
  activeMembers,
  isDirectReview,
  memberLabel,
  type Member,
  type PeopleApi,
  type RoomProps,
  type Submit,
} from "./types";

/** Between the title and its menu, in px (spacing 2). */
const MENU_GAP = 8;

type Controls = Pick<RoomProps, "local" | "busy"> & { readonly submit: Submit };

interface MemberProfiles {
  readonly thread: SharedThread;
  readonly me: PeopleApi["accounts"]["me"] | undefined;
  readonly members: readonly Member[];
  readonly bots: readonly RoomParticipant[];
  /** The bots of this workspace, which have a menu here. */
  readonly own: readonly Bot[];
}

function Members({
  local,
  thread,
  me,
  members,
  bots,
  own,
  action,
}: Pick<Controls, "local"> & MemberProfiles & { readonly action?: ReactNode }) {
  const { room } = local;
  const { open: openMenu, menu } = useBotMenu();
  const self = members.find(({ id }) => id === local.me);
  function person(member: Member) {
    const mine = member.id === local.me;
    const profile = mine
      ? me
      : local.local
        ? thread.peers?.find((peer) => peer.id === member.id)
        : undefined;
    const host = !local.local && member.id === room.host;
    return (
      <DetailMember
        key={member.id}
        avatar={
          <ProfileAvatar
            name={member.name}
            avatar={profile?.avatar ?? ""}
            size="lg"
          />
        }
        name={memberLabel(member, room.members)}
        subtitle={
          profile?.username ? (
            <bdi dir="ltr">{handle(profile.username)}</bdi>
          ) : null
        }
        badge={
          mine
            ? t(host ? "people.roster.youHost" : "people.you")
            : host
              ? t("people.roster.host")
              : null
        }
      />
    );
  }

  const label = t(room.direct ? "people.roster.bots" : "people.roster.members");
  const open = room.status === "open";
  const someLeft = members.length !== room.members.length;
  return (
    <DetailList
      title={
        !room.direct && bots.length > 0 && !open
          ? t("people.roster.membersCount", {
              count: members.length + bots.length,
            })
          : label
      }
      label={label}
      action={action}
      footer={
        room.direct ? (
          thread.directOwner ? (
            tx("people.roster.botOwner", {
              name: (
                <bdi>
                  <PlainText text={thread.directOwner} strict />
                </bdi>
              ),
            })
          ) : null
        ) : open || someLeft ? (
          <>
            {open ? (
              <span className="block">
                {t("people.roster.seats", { count: members.length, limit: 8 })}
              </span>
            ) : null}
            {someLeft ? (
              <span className="block">
                {tx("people.roster.left", {
                  names: (
                    <bdi>
                      <PlainText
                        text={room.members
                          .filter((member) => member.left_after !== undefined)
                          .map((member) => memberLabel(member, room.members))
                          .join(", ")}
                        strict
                      />
                    </bdi>
                  ),
                })}
              </span>
            ) : null}
          </>
        ) : null
      }
    >
      {bots.map(({ key, name, label, botId, ownerLabel }) => (
        <DetailMember
          key={key}
          avatar={<BotAvatar name={name} botId={botId} size="lg" />}
          name={label}
          onMenu={
            botId !== undefined && own.some(({ id }) => id === botId)
              ? (event) => {
                  openMenu(event, botId);
                }
              : undefined
          }
          subtitle={
            room.direct
              ? null
              : tx("people.roster.botOf", {
                  owner: (
                    <bdi>
                      <PlainText text={ownerLabel} strict />
                    </bdi>
                  ),
                })
          }
        />
      ))}
      {!room.direct && self ? person(self) : null}
      {!room.direct &&
        members.map((member) => (member === self ? null : person(member)))}
      {menu}
    </DetailList>
  );
}

function Invitation({ local, busy, submit }: Controls) {
  const [code, setCode] = useState("");
  const [notice, setNotice] = useState<PlainKey | null>(null);
  const field = useRef<HTMLInputElement>(null);
  return (
    <div className="flex flex-col items-start gap-2">
      <p>{t("people.invite.limits")}</p>
      {code !== "" ? (
        <>
          <Input
            ref={field}
            aria-label={t("people.invite")}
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
                setNotice("people.invite.copyFailed");
              };
              if ("clipboard" in navigator) {
                navigator.clipboard.writeText(code).then(() => {
                  setNotice("people.invite.copied");
                }, manual);
              } else manual();
            }}
          >
            <Copy aria-hidden="true" className="size-4" />{" "}
            {t("people.invite.copy")}
          </Button>
          <p role="status" className="text-sm text-muted-foreground">
            {notice && t(notice)}
          </p>
        </>
      ) : null}
      <Button
        disabled={busy}
        variant={code === "" ? "default" : "secondary"}
        onClick={() => {
          submit({ op: "invite", room: local.room.id }, ({ code }) => {
            if (code !== undefined) setCode(code);
            setNotice(null);
          });
        }}
      >
        {t(code === "" ? "people.invite.create" : "people.invite.another")}
      </Button>
    </div>
  );
}

function Lobby(props: Controls & MemberProfiles) {
  const { local, busy, submit } = props;
  const { room } = local;
  const host = room.host === local.me;
  return (
    <>
      {host ? null : (
        <p className="text-muted-foreground">{t("people.room.waiting")}</p>
      )}
      {host && room.members.length < 8 ? <Invitation {...props} /> : null}
      <Members {...props} />
      {host ? (
        <Button
          className="w-full rounded-2xl py-4 text-lg leading-tight"
          disabled={busy || room.members.length < 2}
          onClick={() => {
            submit({ op: "start", room: room.id });
          }}
        >
          {t("people.room.start")}
        </Button>
      ) : null}
    </>
  );
}

function CloseRoom({ local, busy, submit }: Controls) {
  const { room } = local;
  return (
    <Button
      className="
        w-full rounded-2xl bg-background px-4 py-4 text-lg leading-tight
        whitespace-normal text-destructive
        hover:text-destructive
        active:text-destructive
      "
      variant="ghost"
      disabled={busy}
      onClick={() => {
        submit({ op: "close", room: room.id });
      }}
    >
      <LogOut aria-hidden="true" className="size-5 shrink-0" />
      {t(
        room.direct
          ? "people.chat.close"
          : local.local
            ? "people.chat.leave"
            : room.host === local.me
              ? "people.room.closeAll"
              : "people.room.leave",
      )}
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
  drafts,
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
  readonly drafts?: RoomDrafts;
  readonly submit: Submit;
}) {
  const { local, pending, busy } = props;
  const { room } = local;
  const wide = useWide();
  const details = useChatDetails();
  const pane = useRef<HTMLDivElement>(null);
  useParked(pane, details.open);
  const title = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const asideId = useId();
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
  const participants = chatParticipants(local);
  const me = api?.accounts.me;
  const profiles = {
    thread,
    me: me?.id === local.me ? me : undefined,
    members,
    bots: participants,
    own: available,
  };
  const bots = participants.length;
  const counts = room.direct ? bots > 1 : people > 2 || bots > 0;
  const summary = (
    <>
      {!room.direct ? t("people.chat.people", { count: people }) : null}
      {!room.direct && bots > 0 ? " · " : null}
      {room.direct || bots > 0 ? t("people.chat.bots", { count: bots }) : null}
    </>
  );
  // A one-to-one chat with a title says whom it is with, not how many.
  const aside =
    thread.aside === undefined ? null : (
      <bdi id={asideId}>
        <PlainText text={thread.aside} strict />
      </bdi>
    );
  const detail = aside ?? (room.status !== "open" && counts ? summary : null);
  // Below lg the notifications go in the menu of the title.
  const alerts = useRef<(() => void) | null>(null);
  const bell = !wide && Boolean(notifications);
  const { open: openMenu, menu } = useQuickActions();
  const between =
    (Boolean(notice) && !details.open) ||
    (room.status !== "open" && requests > 0);

  return (
    <div className="relative flex min-h-0 flex-1 flex-col chat-container">
      <div
        ref={pane}
        className={cn("contents", between && "log-below")}
        aria-hidden={details.open || undefined}
      >
        <ChatHeader
          navigation={navigation}
          actions={notifications}
          alerts={wide ? null : alerts}
        >
          <h2
            aria-labelledby={aside ? `${titleId} ${asideId}` : titleId}
            className="pointer-events-auto flex min-w-0"
          >
            <HeadingPill
              ref={title}
              avatar={<ThreadAvatar thread={thread} large={!wide} />}
              title={
                <span id={titleId}>
                  <PlainText text={thread.title} strict />
                </span>
              }
              detail={detail}
              opens={t(bell ? "chat.menu.open" : "people.chat.details")}
              onClick={room.status === "open" ? undefined : details.show}
              menu={
                bell
                  ? (event) => {
                      openMenu(
                        event,
                        () => [
                          {
                            label: t("people.chat.details"),
                            icon: Users,
                            onSelect: details.show,
                          },
                          ...alertsAction(alerts),
                        ],
                        { gap: MENU_GAP },
                      );
                    }
                  : undefined
              }
            />
          </h2>
        </ChatHeader>
        {menu}
        {/* The header floats over the log, so what stands between them, if
            anything does, has to clear it by itself. */}
        <div
          className="
            shrink-0
            not-empty:pt-16
            lg:not-empty:pt-12
          "
        >
          {!details.open ? notice : null}
          {room.status !== "open" && requests > 0 ? (
            <div
              className="
                mx-auto flex w-full thread-width px-3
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
                {t("people.review.count", { count: requests })}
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
        </div>
        {room.status === "open" ? (
          <div
            className="
              min-h-0 flex-1 overflow-y-auto overscroll-contain bg-sidebar
            "
          >
            <div
              className="
                mx-auto flex w-full thread-width flex-col gap-6 px-4 pt-16
                safe-bottom
              "
            >
              <Lobby {...controls} {...profiles} />
              <CloseRoom {...controls} />
            </div>
          </div>
        ) : (
          <Conversation
            {...props}
            peers={thread.authors ?? thread.peers}
            message={message ?? null}
            drafts={drafts}
            panelLabel={reviewing ? t("people.review") : undefined}
          >
            {reviewing ? (
              <div id={reviewId} className="py-2">
                <Inbox {...props} request={request ?? null} />
              </div>
            ) : null}
          </Conversation>
        )}
      </div>
      <ChatDetails
        open={details.open}
        title={thread.title}
        avatar={<ThreadAvatar thread={thread} large />}
        summary={summary}
        onBack={details.close}
        returnFocus={title}
      >
        <Members
          local={local}
          {...profiles}
          action={
            local.local && owner && !isDirectReview(local) && api ? (
              <ExpandPicker
                key={room.id}
                api={api}
                local={local}
                bots={available}
                blocked={(busy || api.busy) && !posting}
                onExpanded={details.close}
              />
            ) : null
          }
        />
        {notice}
        {owner ? <CloseRoom {...controls} /> : null}
      </ChatDetails>
    </div>
  );
}
