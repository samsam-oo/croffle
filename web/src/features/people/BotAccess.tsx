import { Ban, Ellipsis, NotebookPen } from "lucide-react";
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
import { handle } from "./address";
import { bytes, type Contact, type Grant, type PeopleApi } from "./types";

export interface Shared {
  readonly id: number;
  readonly name: string;
  readonly label: string;
  readonly grant: Grant;
}

type Action = "rules" | "stop";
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
        return grant.bot_id === other?.bot_id && grant.rules === other.rules;
      }))
  );
}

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
  const { sharing } = contact;
  const username = handle(contact.username);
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
            return { ...grant, rules: rules.trim() ? rules : "" };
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
    const revoking = action === "stop";
    const title = revoking
      ? `Stop sharing ${bot.label} with ${username}?`
      : `Private instructions for ${bot.label}`;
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
            {revoking
              ? "Affected chats will close. Past messages stay visible."
              : `Your AI provider sees these instructions, not ${username}. Replies may still reveal private memory.`}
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
            Sharing changed elsewhere. Copy your edits before reloading.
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
              {revoking ? "Stop sharing" : "Save instructions"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    );
  }
  return (
    <>
      {available.length > 0 ? (
        <SettingsSection title={`Bots you share with ${username}`}>
          <SettingsGroup layout="list">
            {available.map((bot) => (
              <div key={bot.id} className="flex items-center gap-3 px-1 py-2">
                <BotAvatar name={bot.name} botId={bot.id} />
                <bdi className="min-w-0 flex-1 font-medium wrap-anywhere">
                  {bot.label}
                </bdi>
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
