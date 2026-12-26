import { MessageCircle, Share2 } from "lucide-react";
import { useState } from "react";

import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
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

function Friend({
  api,
  contact,
  bots,
  share,
  chat,
}: Omit<Props, "done"> & {
  readonly chat: (remote: number | null, sending: number | null) => void;
}) {
  const [sender, setSender] = useState<number | null>(null);
  const names = botNames(contact.bots);
  const mine = botNames(bots);
  const grants = new Map(contact.sharing.map((grant) => [grant.bot_id, grant]));
  const available = bots.filter(({ id }) => grants.has(id));
  const canDelegate =
    available.length > 0 && contact.bots.some((bot) => bot.allow_bots);
  const sending =
    canDelegate && available.some(({ id }) => id === sender) ? sender : null;
  return (
    <>
      <div className="flex flex-wrap justify-center gap-2">
        <Button
          disabled={api.busy}
          onClick={() => {
            chat(null, null);
          }}
        >
          <MessageCircle aria-hidden="true" className="size-4" /> Message
        </Button>
        {bots.length > 0 ? (
          <Button variant="secondary" onClick={share}>
            <Share2 aria-hidden="true" className="size-4" /> Share bots
          </Button>
        ) : null}
      </div>
      {contact.bots.length > 0 ? (
        <SettingsSection
          title="Bots shared with you"
          description={`You and @${contact.username} can both see every message, including questions for a bot.`}
        >
          {canDelegate ? (
            <SettingsGroup>
              <SettingsRow
                label="Ask as"
                control={
                  <SettingsSelect
                    aria-label="Ask as"
                    disabled={api.busy}
                    value={sending ?? ""}
                    options={[
                      { value: "", label: "Myself" },
                      ...available.map(({ id, name }) => ({
                        value: id,
                        label: mine.get(id) ?? name,
                      })),
                    ]}
                    onValueChange={(value) => {
                      setSender(value === "" ? null : Number(value));
                    }}
                  />
                }
              />
            </SettingsGroup>
          ) : null}
          {contact.bots.map(({ id, name, allow_bots }) => (
            <Button
              key={id}
              variant="ghost"
              className="
                w-full gap-3 rounded-xl px-2 py-2 text-left text-foreground
              "
              disabled={api.busy || (sending !== null && !allow_bots)}
              onClick={() => {
                chat(id, sending);
              }}
            >
              <BotAvatar name={name} size="lg" />
              <span className="flex min-w-0 flex-1 flex-col">
                <bdi className="truncate text-base">{names.get(id)}</bdi>
                <span className="truncate font-normal text-muted-foreground">
                  {allow_bots ? "You or your bots can ask" : "People only"}
                </span>
              </span>
              <span>Ask</span>
              <MessageCircle aria-hidden="true" className="size-4" />
            </Button>
          ))}
        </SettingsSection>
      ) : null}
      {available.length > 0 ? (
        <SettingsSection title={`You share with @${contact.username}`}>
          {available.map(({ id, name }) => (
            <Button
              key={id}
              variant="ghost"
              className="
                w-full gap-3 rounded-xl px-2 py-2 text-left text-foreground
              "
              onClick={share}
            >
              <BotAvatar name={name} />
              <bdi className="min-w-0 flex-1 truncate">{mine.get(id)}</bdi>
              <span className="text-xs text-muted-foreground">
                {grants.get(id)?.allow_bots ? "People and bots" : "People only"}
              </span>
            </Button>
          ))}
        </SettingsSection>
      ) : null}
    </>
  );
}

export function ContactDetail({ api, contact, bots, share, done }: Props) {
  const [confirm, setConfirm] = useState<"remove" | "block" | null>(null);
  const { id: user, relation } = contact;
  async function act(action: SocialAction) {
    try {
      await api.social(action);
      if (action.op !== "accept" && action.op !== "chat") done();
    } catch {
      // The workspace shows the failure. Ask again before another attempt.
      setConfirm(null);
    }
  }
  return (
    <>
      <PersonHeading person={contact} />
      {relation === "friend" ? (
        <Friend
          api={api}
          contact={contact}
          bots={bots}
          share={share}
          chat={(remote, sending) => {
            void act({
              op: "chat",
              title: "",
              members: [{ user, bot_id: remote }],
              bot_id: sending,
            });
          }}
        />
      ) : relation === "incoming" ? (
        <div className="flex flex-wrap justify-center gap-2">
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
        </div>
      ) : (
        <Button
          variant="secondary"
          className="self-center"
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
      {confirm !== null ? (
        <div className="flex flex-col gap-3 rounded-xl bg-surface p-4">
          <p className="wrap-anywhere">
            {confirm === "block" ? "Block" : "Remove"} @{contact.username}?
            {relation === "friend"
              ? " You’ll stop sharing bots and won’t be able to chat together."
              : null}
            {confirm === "block"
              ? " They won’t be able to send friend requests."
              : null}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="secondary"
              onClick={() => {
                setConfirm(null);
              }}
            >
              Cancel
            </Button>
            <Button
              disabled={api.busy}
              variant="destructive"
              onClick={() => {
                void act({ op: confirm, user });
              }}
            >
              {confirm === "block" ? "Block" : "Remove friend"}
            </Button>
          </div>
        </div>
      ) : relation !== "blocked" ? (
        <div className="flex flex-wrap justify-center gap-2">
          {relation === "friend" ? (
            <Button
              variant="ghost"
              onClick={() => {
                setConfirm("remove");
              }}
            >
              Remove friend
            </Button>
          ) : null}
          <Button
            variant="ghost"
            className="text-destructive"
            onClick={() => {
              setConfirm("block");
            }}
          >
            Block
          </Button>
        </div>
      ) : null}
    </>
  );
}
