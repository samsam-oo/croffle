import { Copy, LockKeyhole } from "lucide-react";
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
          Private to your engine and AI provider. Tell your bot which
          conclusions it can share with everyone in this room. Instructions
          guide the AI but cannot guarantee privacy.
        </span>
        <Textarea
          rows={3}
          maxLength={4096}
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

type Tab = "chat" | "inbox" | "sharing";

export function Room({
  inbox,
  submit,
  ...props
}: RoomProps & { readonly inbox: boolean; readonly submit: Submit }) {
  const { local, pending, busy } = props;
  const { room } = local;
  const [selected, setSelected] = useState<Tab>(inbox ? "inbox" : "chat");
  const controls = { local, busy, submit };
  const open = room.status === "open";
  const active = room.status === "active";
  const bot = room.members.find(({ id }) => id === local.me)?.bot;
  const tab = active ? selected : "chat";
  return (
    <>
      {active ? (
        <div
          role="group"
          aria-label="Room views"
          className="flex shrink-0 flex-wrap items-center gap-1 px-3 pb-2"
        >
          <Button
            variant="ghost"
            size="sm"
            aria-pressed={tab === "chat"}
            onClick={() => {
              setSelected("chat");
            }}
          >
            Chat
          </Button>
          {bot ? (
            <Button
              variant="ghost"
              size="sm"
              aria-pressed={tab === "inbox"}
              onClick={() => {
                setSelected("inbox");
              }}
            >
              <LockKeyhole aria-hidden="true" className="size-4" /> Inbox
              {pending.length ? ` (${String(pending.length)})` : ""}
            </Button>
          ) : null}
          <Button
            variant="ghost"
            size="sm"
            aria-pressed={tab === "sharing"}
            onClick={() => {
              setSelected("sharing");
            }}
          >
            Sharing
          </Button>
        </div>
      ) : null}
      {open ? (
        <div
          className="
            flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto
            overscroll-contain px-4 pb-4
          "
        >
          <Lobby {...controls} />
          <CloseRoom {...controls} />
        </div>
      ) : (
        <>
          <div hidden={tab !== "chat"} className="flex min-h-0 flex-1 flex-col">
            <Conversation {...props} />
          </div>
          {active && bot ? (
            <div
              hidden={tab !== "inbox"}
              className="
                flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto
                overscroll-contain px-4 pb-4
              "
            >
              <h3 className="font-semibold wrap-anywhere">
                Private inbox ·{" "}
                <bdi>
                  <PlainText text={bot} strict />
                </bdi>
              </h3>
              <p className="text-sm text-muted-foreground">
                Only your paired devices can see these questions from your bot.
                Replies go to the entire room.
              </p>
              <Inbox {...props} />
            </div>
          ) : null}
          {active ? (
            <div
              hidden={tab !== "sharing"}
              className="
                flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto
                overscroll-contain px-4 pb-4
              "
            >
              <Members local={local} />
              {bot ? <Sharing {...controls} /> : null}
              <CloseRoom {...controls} />
            </div>
          ) : null}
        </>
      )}
    </>
  );
}
