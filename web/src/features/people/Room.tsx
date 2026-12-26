import { Copy, LockKeyhole, Users } from "lucide-react";
import { useRef, useState } from "react";

import { Badge, Button, Input, Textarea } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { Conversation } from "./Conversation";
import { Inbox } from "./Inbox";
import { bytes, memberLabel, type RoomProps, type Submit } from "./types";

type Controls = Pick<RoomProps, "local" | "busy"> & { readonly submit: Submit };

function Members({ local }: Pick<Controls, "local">) {
  const { members, host } = local.room;
  return (
    <div className="flex flex-col gap-2">
      <h3 className="font-semibold">Members · {members.length} of 8</h3>
      <ul className="flex flex-col gap-2">
        {members.map((member) => (
          <li
            key={member.id}
            className="
              flex flex-wrap items-center gap-2 rounded-lg bg-surface-raised
              px-3 py-2 wrap-anywhere
            "
          >
            <bdi className="font-medium">
              <PlainText text={memberLabel(member, members)} strict />
            </bdi>
            {member.id === local.me ? (
              <Badge variant="secondary">You</Badge>
            ) : null}
            {member.id === host ? <Badge variant="outline">Host</Badge> : null}
            {member.bot === null ? null : (
              <span className="text-sm text-muted-foreground">
                Bot:{" "}
                <bdi>
                  <PlainText text={member.bot} strict />
                </bdi>{" "}
                ·{" "}
                {member.allow_bots
                  ? "Answers people and bots"
                  : "Answers people only"}
              </span>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

function Invitation({ local, busy, submit }: Controls) {
  const [code, setCode] = useState("");
  const [notice, setNotice] = useState("");
  const field = useRef<HTMLInputElement>(null);
  return (
    <div
      className="
        flex flex-col items-start gap-2 rounded-xl bg-surface-raised p-3
      "
    >
      <p>
        Send a separate invite privately to each person. Each works once for 10
        minutes.
      </p>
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

function Lobby(props: Controls) {
  const { local, busy, submit } = props;
  const { room } = local;
  const host = room.host === local.me;
  return (
    <>
      <p className="text-muted-foreground">
        {host
          ? "Invite up to seven people. Starting locks this member list and ends all invites."
          : "Waiting for the host to start. More people can join until then."}{" "}
        Everyone will see all messages.
      </p>
      {host && room.members.length < 8 ? <Invitation {...props} /> : null}
      <Members local={local} />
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

function Sharing({ local, busy, submit }: Controls) {
  // A poll must neither erase a draft nor make it look based on newer rules.
  const [draft, setDraft] = useState<{ revision: number; text: string } | null>(
    null,
  );
  const rules = draft?.text ?? local.rules;
  const changed = draft !== null && draft.revision !== local.revision;
  const long = bytes(rules) > 4096;
  return (
    <div className="flex flex-col items-start gap-2">
      <label className="flex w-full flex-col gap-2">
        <span className="font-semibold">Sharing instructions</span>
        <span className="text-sm text-muted-foreground">
          Tell your bot what it can share with everyone in this chat. Your AI
          provider sees these instructions, not the other members.{" "}
          {local.local ? "Your rules for each friend still apply. " : ""}
          Instructions guide the AI but cannot guarantee privacy.
        </span>
        <Textarea
          rows={3}
          maxLength={4097}
          placeholder="You can share when I’m free, but not what’s on my calendar. Ask before making plans."
          value={rules}
          disabled={busy}
          aria-invalid={long}
          autoComplete="off"
          onChange={(event) => {
            setDraft({
              revision: draft?.revision ?? local.revision,
              text: event.currentTarget.value,
            });
          }}
        />
      </label>
      {long ? (
        <p role="alert" className="text-sm text-destructive">
          Use at most 4,096 bytes.
        </p>
      ) : null}
      {changed ? (
        <>
          <p role="alert">
            The instructions changed elsewhere. Copy any edits you want to keep
            before reloading.
          </p>
          <Button
            variant="secondary"
            onClick={() => {
              setDraft(null);
            }}
          >
            Reload instructions
          </Button>
        </>
      ) : (
        <Button
          disabled={busy || long || rules === local.rules}
          onClick={() => {
            submit(
              {
                op: "rules",
                room: local.room.id,
                rules,
                revision: local.revision,
              },
              () => {
                setDraft(null);
              },
            );
          }}
        >
          Save instructions
        </Button>
      )}
    </div>
  );
}

function CloseRoom({ local, busy, submit }: Controls) {
  const [confirm, setConfirm] = useState(false);
  const host = local.room.host === local.me;
  return confirm ? (
    <div className="flex flex-col gap-3 rounded-xl bg-surface-raised p-3">
      <p>
        Close this room for everyone? This stops new messages and bot access. It
        cannot recall copies of past messages.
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
          Close for everyone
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
      {host ? "Close room" : "Leave room"}
    </Button>
  );
}

export function Room({
  inbox: review,
  onReview,
  request,
  message,
  submit,
  ...props
}: RoomProps & {
  readonly inbox: boolean;
  readonly onReview: (open: boolean) => void;
  readonly request?: string | null;
  readonly message?: string | null;
  readonly submit: Submit;
}) {
  const { local, pending, busy } = props;
  const { room } = local;
  const [details, setDetails] = useState(false);
  const controls = { local, busy, submit };
  if (room.status === "open") {
    return (
      <div
        className="
          flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-contain
          px-4 pb-4
        "
      >
        <Lobby {...controls} />
        <CloseRoom {...controls} />
      </div>
    );
  }
  const bot = room.members.find(({ id }) => id === local.me)?.bot;
  const requests = pending.filter((item) => item.room === room.id).length;
  return (
    <Conversation {...props} message={message ?? null}>
      {room.status === "active" ? (
        <>
          <div className="flex flex-wrap items-center gap-1">
            <Button
              variant="ghost"
              size="sm"
              aria-expanded={details}
              onClick={() => {
                setDetails(!details);
              }}
            >
              <Users aria-hidden="true" className="size-4" />
              {bot ? "Members & sharing" : "Chat details"}
            </Button>
            {bot && requests > 0 ? (
              <Button
                variant="secondary"
                size="sm"
                aria-expanded={review}
                onClick={() => {
                  onReview(!review);
                }}
              >
                <LockKeyhole aria-hidden="true" className="size-4" />
                Private requests ({requests})
              </Button>
            ) : null}
          </div>
          {review && requests > 0 && bot ? (
            <div className="py-2">
              <Inbox {...props} request={request ?? null} />
            </div>
          ) : null}
          <div hidden={!details} className="flex flex-col gap-4 py-3">
            <Members local={local} />
            {bot ? <Sharing {...controls} /> : null}
            <CloseRoom {...controls} />
          </div>
        </>
      ) : null}
    </Conversation>
  );
}
