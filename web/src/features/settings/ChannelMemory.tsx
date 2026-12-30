import { useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { idTexts, IdList } from "./ChannelIds";
import { ChoiceRow, SwitchRow } from "./ChannelRows";
import type { ChannelConfig, MemoryScope, Rules } from "./channels";
import { Confirm } from "./McpPage";

/** Memory, profile, and whom they are for. */
type Sharing = Pick<
  Rules,
  | "memory"
  | "user_profile"
  | "memory_scope"
  | "memory_users"
  | "memory_in_rooms"
>;

const SCOPES: readonly (readonly [MemoryScope, PlainKey])[] = [
  ["selected", "channelRules.memory.audience.selected"],
  ["all", "channelRules.memory.audience.all"],
];

/** What the rules share, for a question; null is nothing. */
function sharedKey({
  memory,
  user_profile: profile,
}: Sharing): PlainKey | null {
  if (memory) {
    return profile
      ? "channelRules.memory.ask.shared.both"
      : "channelRules.memory.ask.shared.memory";
  }
  return profile ? "channelRules.memory.ask.shared.profile" : null;
}

/** What the closed details say. */
export function sharingSummary(rules: Sharing): string {
  if (!rules.memory && !rules.user_profile) return t("channelRules.off");
  const what = t(
    !rules.user_profile
      ? "channelRules.memory.memory"
      : rules.memory
        ? "channelRules.memory.both"
        : "channelRules.memory.profile",
  );
  switch (rules.memory_scope) {
    case "selected":
      return t("channelRules.memory.summary.selected", {
        what,
        count: rules.memory_users.length,
      });
    case "all":
      return t("channelRules.memory.summary.all", { what });
    case "listed":
      return t("channelRules.memory.summary.listed", { what });
  }
}

/** A change that shows private notes to more people, before it is made. */
interface Asked {
  readonly change: Partial<Sharing>;
  /** What was shared when it was asked. */
  readonly basis: string;
}

/**
 * What answers may use besides the conversation, for whom, and where.
 * Turned on again, it is for the people and places chosen before, shown
 * right below. A wider audience is asked about first and never takes the
 * channels along: those are a choice of their own each time.
 */
export function MemoryRows({
  rules,
  config,
  provider,
  base,
  disabled,
  onChange,
}: {
  readonly rules: Rules;
  readonly config: ChannelConfig;
  readonly provider: "discord" | "slack";
  /** The rules of every channel, which alone cover direct messages. */
  readonly base: boolean;
  readonly disabled: boolean;
  readonly onChange: (change: Partial<Rules>) => void;
}) {
  const region = useRef<HTMLDivElement>(null);
  /** The control that asked; it gets the focus back. */
  const asker = useRef<HTMLElement | null>(null);
  const [pending, setPending] = useState<Asked | null>(null);
  const { memory_scope: scope, memory_in_rooms: inRooms } = rules;
  const shared = sharedKey(rules);
  const basis = JSON.stringify([
    rules.memory,
    rules.user_profile,
    scope,
    rules.memory_users,
    inRooms,
    config.users,
  ]);
  /** Slack's IDs of bots, which may be listed for access but not here. */
  const isBot = (id: string) => provider === "slack" && id.startsWith("B");
  // What was asked no longer fits once another device changed the sharing.
  const asked = pending?.basis === basis && !disabled ? pending : null;

  const ask = (change: Partial<Sharing>) => {
    const active = document.activeElement;
    asker.current =
      active instanceof HTMLElement && region.current?.contains(active) === true
        ? active
        : null;
    setPending({ change, basis });
  };
  const close = () => {
    setPending(null);
    asker.current?.focus();
  };
  const apply = (change: Partial<Sharing>) => {
    setPending(null);
    onChange(change);
  };

  const choose = (next: MemoryScope) => {
    if (shared === null || next === scope) {
      close();
      return;
    }
    const change: Partial<Sharing> = {
      memory_scope: next,
      memory_in_rooms: false,
      // The people who had it so far, by name from now on.
      ...(next === "selected" && scope === "listed"
        ? { memory_users: config.users.filter((id) => !isBot(id)) }
        : {}),
    };
    if (scope === "all") {
      apply(change);
      return;
    }
    ask(change);
  };

  /** What a change asks, and the button that makes it. */
  const wordsOf = (change: Partial<Sharing>) => {
    const what = shared === null ? "" : t(shared);
    const { memory_scope: next, memory_users: users } = change;
    if (next === undefined) {
      return {
        question: t(
          base
            ? "channelRules.memory.ask.rooms"
            : "channelRules.memory.ask.room",
          { shared: what },
        ),
        confirm: t(
          base
            ? "channelRules.memory.ask.useRooms"
            : "channelRules.memory.ask.useRoom",
        ),
      };
    }
    const count = (users ?? rules.memory_users).length;
    const people =
      next === "all"
        ? t(
            config.all_users
              ? "channelRules.memory.ask.people.strangers"
              : "channelRules.memory.ask.people.all",
          )
        : count === 0
          ? t("channelRules.memory.ask.people.next")
          : t("channelRules.memory.ask.people.chosen", { count });
    return {
      question: t("channelRules.memory.ask", { shared: what, people }),
      confirm: t(
        next === "all"
          ? "channelRules.memory.ask.shareAll"
          : "channelRules.memory.ask.shareChosen",
      ),
    };
  };

  const wanted = asked?.change.memory_scope ?? scope;
  return (
    <div
      ref={region}
      className="flex flex-col"
      data-settings-escape={asked === null ? undefined : ""}
      onKeyDown={(event) => {
        if (event.key === "Escape" && asked !== null) {
          event.preventDefault();
          close();
        }
      }}
    >
      <SwitchRow
        label={t("channelRules.memory.useMemory")}
        checked={rules.memory}
        disabled={disabled}
        onChange={(memory) => {
          apply({ memory });
        }}
      />
      <SwitchRow
        label={t("channelRules.memory.useProfile")}
        checked={rules.user_profile}
        disabled={disabled}
        onChange={(profile) => {
          apply({ user_profile: profile });
        }}
      />
      {shared === null ? null : (
        <>
          <ChoiceRow
            label={t("channelRules.memory.audience")}
            value={wanted === "listed" ? null : wanted}
            choices={SCOPES.map(([id, label]) => [id, t(label)] as const)}
            unset={t("channelRules.memory.audience.listed")}
            disabled={disabled}
            onChange={choose}
          />
          {scope === "listed" && config.users.length === 0 ? (
            <p className="px-3 py-1 text-sm text-warning">
              {t("channelRules.memory.audience.noneListed")}
            </p>
          ) : null}
          {scope === "selected" ? (
            <IdList
              provider={provider}
              kind="users"
              text={{
                ...idTexts(provider).users,
                title: t("channelRules.memory.people"),
                empty: t("channelRules.memory.people.empty"),
              }}
              ids={rules.memory_users}
              disabled={disabled}
              refuse={(id) =>
                isBot(id)
                  ? () => t("channelRules.memory.people.bot", { id })
                  : null
              }
              onChange={(users) => {
                apply({ memory_users: users });
              }}
            />
          ) : null}
          {scope === "listed" ? null : (
            <SwitchRow
              label={t(
                base ? "channelRules.memory.rooms" : "channelRules.memory.room",
              )}
              description={
                !inRooms && base && !rules.dm
                  ? t("channelRules.memory.rooms.noDirect")
                  : undefined
              }
              checked={inRooms}
              disabled={disabled}
              onChange={(on) => {
                if (!on) {
                  apply({ memory_in_rooms: false });
                  return;
                }
                ask({ memory_in_rooms: true });
              }}
            />
          )}
        </>
      )}
      <div aria-live="polite">
        {asked === null ? null : (
          <div className="px-3 py-2">
            <Confirm
              {...wordsOf(asked.change)}
              keep={t("channelRules.memory.ask.keep")}
              destructive={false}
              busy={false}
              focusKeep={false}
              onConfirm={() => {
                onChange(asked.change);
                close();
              }}
              onKeep={close}
            />
          </div>
        )}
      </div>
    </div>
  );
}
