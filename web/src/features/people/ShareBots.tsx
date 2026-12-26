import { useId, useMemo, useRef, useState } from "react";

import { Button, Checkbox, CheckboxRow, Textarea } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { reveal } from "../chat/text";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { ProfileAvatar } from "./ProfileAvatar";
import { bytes, type Contact, type Grant, type PeopleApi } from "./types";

/** Also used by the sender picker, where labels must be plain strings. */
export function botNames(bots: readonly Pick<Bot, "id" | "name">[]) {
  return botLabels(
    bots.map(({ id, name }) => ({
      id,
      name: reveal(name, true)
        .map((part) => (part.hidden ? part.code : part.text))
        .join(""),
    })),
  );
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

function draftFor(grants: Grant[]) {
  return {
    original: grants,
    choices: new Map<number, { enabled: boolean; grant: Grant }>(
      grants.map((grant) => [grant.bot_id, { enabled: true, grant }]),
    ),
  };
}

export function ShareBots({
  api,
  contact,
  bots,
  done,
}: {
  readonly api: PeopleApi;
  readonly contact: Contact;
  readonly bots: readonly Bot[];
  readonly done: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const field = useId();
  const [draft, setDraft] = useState(() => draftFor(contact.sharing));
  const stale = !same(draft.original, contact.sharing);
  const revoking = draft.original.some(({ bot_id, allow_bots }) => {
    const choice = draft.choices.get(bot_id);
    return !choice?.enabled || (allow_bots && !choice.grant.allow_bots);
  });
  const names = useMemo(() => botNames(bots), [bots]);
  const sharing: Grant[] = [];
  const long = new Set<number>();
  for (const { enabled, grant } of draft.choices.values()) {
    if (!enabled) continue;
    if (bytes(grant.rules) > 4096) long.add(grant.bot_id);
    sharing.push(
      grant.rules !== "" && !grant.rules.trim()
        ? { ...grant, rules: "" }
        : grant,
    );
  }
  // Toggling a bot off and back on must not silently erase its restrictions.
  function change(enabled: boolean, grant: Grant) {
    setDraft({
      original: draft.original,
      choices: new Map(draft.choices).set(grant.bot_id, { enabled, grant }),
    });
  }
  async function save() {
    try {
      await api.social({ op: "share", user: contact.id, sharing });
      // A late save must not reopen this profile after navigating back.
      if (panel.current !== null) done();
    } catch {
      // The shell shows the error; keep the private draft here.
    }
  }
  return (
    <div ref={panel} className="flex min-w-0 flex-col gap-4">
      <div className="flex items-center gap-3">
        <ProfileAvatar name={contact.name} avatar={contact.avatar} size="lg" />
        <div className="flex min-w-0 flex-col gap-1">
          <h3 className="text-lg font-semibold wrap-anywhere">
            Share with @{contact.username}
          </h3>
          <p className="text-sm text-muted-foreground">
            Choose which bots they can ask.
            {draft.original.length > 0
              ? " Uncheck a bot to stop sharing it."
              : null}
          </p>
        </div>
      </div>
      {bots.map(({ id, name }) => {
        const label = names.get(id) ?? name;
        const error = `${field}-${String(id)}`;
        const { enabled, grant } = draft.choices.get(id) ?? {
          enabled: false,
          grant: { bot_id: id, rules: "", allow_bots: false },
        };
        return (
          <section key={id} aria-label={label} className="flex flex-col gap-2">
            <CheckboxRow
              checked={enabled}
              disabled={api.busy}
              label={label}
              className="py-2"
              media={<BotAvatar name={name} size="lg" />}
              onCheckedChange={(on) => {
                change(on, grant);
              }}
            />
            {enabled ? (
              <div className="flex min-w-0 flex-col gap-2 px-2">
                <label
                  className="
                    flex flex-col gap-2 text-sm font-medium wrap-anywhere
                  "
                >
                  <span>
                    What can <bdi>{label}</bdi> share?
                  </span>
                  <Textarea
                    rows={3}
                    className="font-normal"
                    disabled={api.busy}
                    value={grant.rules}
                    maxLength={4097}
                    autoComplete="off"
                    aria-invalid={long.has(id)}
                    aria-describedby={long.has(id) ? error : undefined}
                    placeholder="Tell them when I’m free, but keep event names private. Ask me before making plans."
                    onChange={(event) => {
                      change(true, { ...grant, rules: event.target.value });
                    }}
                  />
                </label>
                {long.has(id) ? (
                  <p
                    id={error}
                    role="alert"
                    className="text-sm text-destructive"
                  >
                    Use at most 4,096 bytes for these instructions.
                  </p>
                ) : null}
                <Checkbox
                  disabled={api.busy}
                  checked={grant.allow_bots}
                  label={`Also let @${contact.username}’s bots ask ${label}`}
                  onCheckedChange={(allowed) => {
                    change(true, { ...grant, allow_bots: allowed });
                  }}
                />
              </div>
            ) : null}
          </section>
        );
      })}
      {sharing.length > 0 ? (
        <div
          className="
            flex flex-col gap-1 text-sm wrap-anywhere text-muted-foreground
          "
        >
          <p className="font-medium text-foreground">
            Everyone in the chat sees questions and replies.
          </p>
          <p>
            Bots use your AI account and can draw on private memory. Your AI
            provider receives your instructions, not @{contact.username}. Bots
            can still reveal more than you intend.
          </p>
        </div>
      ) : null}
      {stale && !api.busy ? (
        <>
          <p role="alert">
            Sharing changed on another device. Copy any edits you want to keep
            before reloading.
          </p>
          <Button
            variant="secondary"
            className="self-start"
            onClick={() => {
              setDraft(draftFor(contact.sharing));
            }}
          >
            Reload sharing
          </Button>
        </>
      ) : (
        <>
          {revoking ? (
            <p role="status" className="text-sm text-warning">
              Stopping sharing or turning off questions from bots closes the
              affected chats. Past messages stay visible.
            </p>
          ) : null}
          <div className="flex flex-wrap items-center gap-2">
            <Button
              disabled={
                api.busy || long.size > 0 || same(sharing, contact.sharing)
              }
              onClick={() => {
                void save();
              }}
            >
              {revoking && sharing.length === 0
                ? "Stop sharing"
                : "Save sharing"}
            </Button>
            <Button variant="ghost" disabled={api.busy} onClick={done}>
              Cancel
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
