import { useRef, useState } from "react";

import { ID_TEXTS, IdList } from "./ChannelIds";
import { ChoiceRow, SwitchRow, type Choices } from "./ChannelRows";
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

const SCOPES: Choices<MemoryScope> = [
  ["selected", "People I choose"],
  ["all", "Everyone the bot answers"],
];

/** What the rules share, in words; null is nothing. */
function sharedText({ memory, user_profile: profile }: Sharing): string | null {
  if (memory) {
    return profile ? "the bot’s memory and your profile" : "the bot’s memory";
  }
  return profile ? "your profile" : null;
}

/** For whom, as part of a sentence. */
const AUDIENCE: Readonly<Record<MemoryScope, string>> = {
  selected: "the people you chose",
  all: "everyone the bot answers",
  listed: "the people listed by ID on the Access tab",
};

/** What the closed details say. */
export function sharingSummary(rules: Sharing): string {
  if (!rules.memory && !rules.user_profile) return "Off";
  const what = !rules.user_profile
    ? "Memory"
    : rules.memory
      ? "Both"
      : "Profile";
  switch (rules.memory_scope) {
    case "selected":
      return `${what}, ${String(rules.memory_users.length)} chosen`;
    case "all":
      return `${what}, everyone`;
    case "listed":
      return `${what}, listed people`;
  }
}

/** A change that shows private notes to more people, before it is made. */
interface Asked {
  readonly question: string;
  readonly confirm: string;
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
  const shared = sharedText(rules);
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

  const ask = (question: string, confirm: string, change: Partial<Sharing>) => {
    const active = document.activeElement;
    asker.current =
      active instanceof HTMLElement && region.current?.contains(active) === true
        ? active
        : null;
    setPending({ question, confirm, change, basis });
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
    const count = (change.memory_users ?? rules.memory_users).length;
    const people =
      next === "all"
        ? `everyone the bot answers${config.all_users ? ", also people you do not know" : ""}`
        : count === 0
          ? "people you add next"
          : `${String(count)} ${count === 1 ? "person" : "people"} on your list`;
    ask(
      `Use ${shared} in answers to ${people}? They can ask for anything in it, private details included. ${
        base
          ? "Channels stay off until you turn them on."
          : "This channel stays off until you turn it on."
      }`,
      next === "all" ? "Share with everyone" : "Share with them",
      change,
    );
  };

  const wanted = asked?.change.memory_scope ?? scope;
  // Documents can be changed only with the app's own tools.
  const changeable = rules.app_tools
    ? " People can ask the bot to change it."
    : "";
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
      <p className="px-3 py-1 text-sm text-muted-foreground">
        The bot judges from the conversation who is speaking and what matters.
        Answers may give this away to everyone in it.
      </p>
      <SwitchRow
        label="Use the bot’s memory"
        description={`What the bot has noted.${changeable}${
          provider === "discord"
            ? " It also takes notes from these conversations, as set under Automatic learning for the bot."
            : ""
        }`}
        checked={rules.memory}
        disabled={disabled}
        onChange={(memory) => {
          apply({ memory });
        }}
      />
      <SwitchRow
        label="Use your profile"
        description={`What all your bots know about you.${changeable}`}
        checked={rules.user_profile}
        disabled={disabled}
        onChange={(profile) => {
          apply({ user_profile: profile });
        }}
      />
      {shared === null ? null : (
        <>
          <ChoiceRow
            label="Use them in answers to"
            description={
              scope === "listed"
                ? `From an earlier version: people and channels listed by ID on the Access tab, and direct messages.${
                    provider === "discord" ? " A role is not enough." : ""
                  }`
                : scope === "all"
                  ? "Anyone the bot answers can ask for what is in them."
                  : undefined
            }
            value={wanted === "listed" ? null : wanted}
            choices={SCOPES}
            unset="Listed people"
            disabled={disabled}
            onChange={choose}
          />
          {scope === "listed" && config.users.length === 0 ? (
            <p className="px-3 py-1 text-sm text-warning">
              No one is listed by ID, so nothing is used.
            </p>
          ) : null}
          {scope === "selected" ? (
            <IdList
              provider={provider}
              kind="users"
              text={{
                ...ID_TEXTS[provider].users,
                title: "People who get them",
                empty:
                  "No one yet, so nothing is used. This does not let anyone in.",
              }}
              ids={rules.memory_users}
              disabled={disabled}
              refuse={(id) =>
                isBot(id) ? `“${id}” is a bot. Only people get them.` : null
              }
              onChange={(users) => {
                apply({ memory_users: users });
              }}
            />
          ) : null}
          {scope === "listed" ? null : (
            <SwitchRow
              label={base ? "Also in channels" : "Use them in this channel"}
              description={
                inRooms
                  ? "Everyone who can read the channel sees the answers."
                  : base
                    ? rules.dm
                      ? "Off: only in direct messages."
                      : "Off: nothing is used while direct messages are off."
                    : "Off: nothing is used here."
              }
              checked={inRooms}
              disabled={disabled}
              onChange={(on) => {
                if (!on) {
                  apply({ memory_in_rooms: false });
                  return;
                }
                ask(
                  `Use ${shared} in ${base ? "channels" : "this channel"}, too? Everyone who can read ${base ? "them" : "it"} sees the answers, not only ${AUDIENCE[scope]}.`,
                  base ? "Use in channels" : "Use here",
                  { memory_in_rooms: true },
                );
              }}
            />
          )}
        </>
      )}
      <div aria-live="polite">
        {asked === null ? null : (
          <div className="px-3 py-2">
            <Confirm
              question={asked.question}
              confirm={asked.confirm}
              keep="Keep as is"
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
