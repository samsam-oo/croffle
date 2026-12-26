import { useMemo, useState } from "react";

import { Button, Checkbox, CheckboxRow, Textarea } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { reveal } from "../chat/text";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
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
  const [draft, setDraft] = useState(() => draftFor(contact.sharing));
  const stale = !same(draft.original, contact.sharing);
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
      done();
    } catch {
      // The shell shows the error; keep the private draft here.
    }
  }
  return (
    <div className="flex flex-col gap-4">
      <h3 className="text-lg font-semibold wrap-anywhere">
        Share with @{contact.username}
      </h3>
      <p className="text-sm text-muted-foreground">
        They can ask each bot you select. A bot uses your AI account and can
        draw on private memory. Only you and your AI provider see your rules,
        but the bot may still reveal too much.
      </p>
      {bots.map(({ id, name }) => {
        const label = names.get(id) ?? name;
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
              media={<BotAvatar name={name} />}
              onCheckedChange={(on) => {
                change(on, grant);
              }}
            />
            {enabled ? (
              <div className="flex flex-col gap-2 px-2">
                <Checkbox
                  disabled={api.busy}
                  checked={grant.allow_bots}
                  label={`Also let @${contact.username}’s bots ask ${label}`}
                  onCheckedChange={(allowed) => {
                    change(true, { ...grant, allow_bots: allowed });
                  }}
                />
                <label
                  className="
                    flex flex-col gap-2 text-sm font-medium wrap-anywhere
                  "
                >
                  What can {label} share?
                  <Textarea
                    rows={2}
                    disabled={api.busy}
                    value={grant.rules}
                    maxLength={4097}
                    autoComplete="off"
                    aria-invalid={long.has(id)}
                    placeholder="Share when I’m free, not what’s on my calendar. Ask before making plans."
                    onChange={(event) => {
                      change(true, { ...grant, rules: event.target.value });
                    }}
                  />
                </label>
                {long.has(id) ? (
                  <p role="alert" className="text-sm text-destructive">
                    Use at most 4,096 bytes for these rules.
                  </p>
                ) : null}
              </div>
            ) : null}
          </section>
        );
      })}
      {stale ? (
        <>
          <p role="alert">
            Sharing changed on another device. Copy any edits you want to keep
            before reloading.
          </p>
          <Button
            variant="secondary"
            onClick={() => {
              setDraft(draftFor(contact.sharing));
            }}
          >
            Reload sharing
          </Button>
        </>
      ) : (
        <Button
          className="self-start"
          disabled={api.busy || long.size > 0 || same(sharing, contact.sharing)}
          onClick={() => {
            void save();
          }}
        >
          Save sharing
        </Button>
      )}
    </div>
  );
}
