import { Ban, Bot, Ellipsis, NotebookPen, UserRound } from "lucide-react";
import { useId, useRef, useState } from "react";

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
  Textarea,
  Tooltip,
  useQuickActions,
  type QuickAction,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { bytes, type Contact, type Grant, type PeopleApi } from "./types";

export interface Shared {
  readonly id: number;
  readonly name: string;
  readonly label: string;
  readonly grant: Grant;
}

type Action = "rules" | "allow" | "limit" | "stop";
interface Draft {
  readonly action: Action;
  readonly bot: Shared;
  readonly original: Grant[];
  readonly rules: string;
}

function same(a: Grant[], b: Grant[]) {
  return (
    a === b ||
    (a.length === b.length &&
      a.every((grant, i) => {
        const other = b[i];
        return (
          grant.bot_id === other?.bot_id &&
          grant.rules === other.rules &&
          grant.allow_bots === other.allow_bots
        );
      }))
  );
}

const confirm = {
  rules: "Save instructions",
  allow: "Allow questions",
  limit: "Limit access",
  stop: "Stop sharing",
};

export function BotAccess({
  api,
  contact,
  available,
}: {
  readonly api: PeopleApi;
  readonly contact: Contact;
  readonly available: readonly Shared[];
}) {
  const { open, menu } = useQuickActions();
  const trigger = useRef<HTMLButtonElement | null>(null);
  const error = useId();
  const [draft, setDraft] = useState<Draft | null>(null);
  const { username, sharing } = contact;
  function actions(bot: Shared): QuickAction[] {
    function edit(action: Action) {
      setDraft({ action, bot, original: sharing, rules: bot.grant.rules });
    }
    return [
      {
        label: "Private instructions",
        icon: NotebookPen,
        onSelect: () => {
          edit("rules");
        },
      },
      bot.grant.allow_bots
        ? {
            label: `Limit to @${username}`,
            icon: UserRound,
            onSelect: () => {
              edit("limit");
            },
          }
        : {
            label: "Allow questions from their bots",
            icon: Bot,
            onSelect: () => {
              edit("allow");
            },
          },
      {
        label: "Stop sharing",
        icon: Ban,
        onSelect: () => {
          edit("stop");
        },
      },
    ];
  }
  async function save(edit: Draft) {
    const { action, bot, rules } = edit;
    const next =
      action === "stop"
        ? sharing.filter((grant) => grant.bot_id !== bot.id)
        : sharing.map((grant) => {
            if (grant.bot_id !== bot.id) return grant;
            return action === "rules"
              ? { ...grant, rules: rules.trim() ? rules : "" }
              : { ...grant, allow_bots: action === "allow" };
          });
    try {
      await api.social({ op: "share", user: contact.id, sharing: next });
      setDraft((current) => (current === edit ? null : current));
    } catch {
      // Keep the draft on failure. The workspace reports the error.
    }
  }
  function editor(edit: Draft) {
    const { action, bot, rules, original } = edit;
    const current = available.find((item) => item.id === bot.id);
    // The API replaces all grants. Even another bot's edit invalidates this draft.
    const stale = !current || !same(original, sharing);
    const long = action === "rules" && bytes(rules) > 4096;
    const revoking = action === "limit" || action === "stop";
    const title =
      action === "rules"
        ? `Private instructions for ${bot.label}`
        : action === "allow"
          ? `Let @${username}’s bots ask ${bot.label}?`
          : action === "limit"
            ? `Limit ${bot.label} to @${username}?`
            : `Stop sharing ${bot.label} with @${username}?`;
    return (
      <DialogContent
        className="wrap-anywhere"
        onCloseAutoFocus={(event) => {
          if (trigger.current?.isConnected) {
            event.preventDefault();
            trigger.current.focus({ preventScroll: true });
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>
            {revoking ? (
              "Affected chats will close. Past messages stay visible."
            ) : (
              <>
                {action === "allow"
                  ? `Bots shared by @${username} will also be able to ask questions. `
                  : `Your AI provider receives these instructions, not @${username}. `}
                Everyone in the chat sees questions and replies. Bots use your
                AI account and can draw on private memory. They can reveal more
                than you intend.
              </>
            )}
          </DialogDescription>
        </DialogHeader>
        {action === "rules" ? (
          <Textarea
            aria-label={title}
            rows={4}
            disabled={api.busy}
            value={rules}
            maxLength={4097}
            autoComplete="off"
            aria-invalid={long}
            aria-describedby={long ? error : undefined}
            onChange={(event) => {
              setDraft({ ...edit, rules: event.target.value });
            }}
          />
        ) : null}
        {long ? (
          <p role="alert" id={error} className="text-sm text-destructive">
            Use at most 4,096 bytes for these instructions.
          </p>
        ) : null}
        {stale && !api.busy ? (
          <p role="alert">
            Sharing changed on another device. Copy any edits you want to keep
            before reloading.
          </p>
        ) : null}
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">Cancel</Button>
          </DialogClose>
          {stale && !api.busy ? (
            <Button
              onClick={() => {
                if (current && action === "rules")
                  setDraft({
                    action,
                    bot: current,
                    original: sharing,
                    rules: current.grant.rules,
                  });
                else setDraft(null);
              }}
            >
              Reload sharing
            </Button>
          ) : (
            <Button
              variant={revoking ? "destructive" : "default"}
              disabled={
                api.busy ||
                stale ||
                long ||
                (action === "rules" &&
                  (rules.trim() ? rules : "") === bot.grant.rules)
              }
              onClick={() => {
                void save(edit);
              }}
            >
              {confirm[action]}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    );
  }
  return (
    <>
      {available.length > 0 ? (
        <SettingsSection title={`Bots you share with @${username}`}>
          <SettingsGroup layout="list">
            {available.map((bot) => (
              <div key={bot.id} className="flex items-center gap-3 px-1 py-2">
                <BotAvatar name={bot.name} />
                <span className="flex min-w-0 flex-1 flex-col wrap-anywhere">
                  <bdi className="font-medium">{bot.label}</bdi>
                  <span className="text-sm text-muted-foreground">
                    {bot.grant.allow_bots
                      ? `@${username} and their bots can ask`
                      : `@${username} can ask, but not their bots`}
                  </span>
                </span>
                <Tooltip label={`Manage access to ${bot.label}`}>
                  {(props) => (
                    <Button
                      {...props}
                      variant="ghost"
                      size="icon"
                      aria-haspopup="menu"
                      disabled={api.busy}
                      onClick={(event) => {
                        trigger.current = event.currentTarget;
                        open(event, () => actions(bot));
                      }}
                    >
                      <Ellipsis aria-hidden="true" className="size-5" />
                    </Button>
                  )}
                </Tooltip>
              </div>
            ))}
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      {menu}
      <Dialog
        open={draft !== null}
        onOpenChange={(shown) => {
          if (!shown) setDraft(null);
        }}
      >
        {draft ? editor(draft) : null}
      </Dialog>
    </>
  );
}
