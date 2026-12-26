import { XIcon } from "lucide-react";
import { useRef, useState } from "react";

import { Button, SettingsGroup, SettingsSection } from "../../ui";
import { ContextRows, contextSummary } from "./ChannelContext";
import { MemoryRows, sharingSummary } from "./ChannelMemory";
import {
  changed,
  duration,
  emojiName,
  emojiProblem,
  keywordsProblem,
  picks,
  presetOf,
  PRESETS,
} from "./channelPresets";
import {
  ChoiceRow,
  numberChoices,
  SwitchRow,
  TextRow,
  type Choices,
} from "./ChannelRows";
import {
  allowsRoom,
  isChat,
  MAX_IDS,
  PROVIDERS,
  readIds,
  type ChannelConfig,
  type Decision,
  type Incoming,
  type MatchMode,
  type ReplyPlace,
  type Rules,
  type ThreadMode,
} from "./channels";
import { ChannelTester } from "./ChannelTester";
import { Expander } from "./Expander";
import { Problem } from "./Problem";

const MATCH_MODES: Choices<MatchMode> = [
  ["contains", "Contains a keyword"],
  ["starts", "Starts with a keyword"],
  ["exact", "Is exactly a keyword"],
  ["regex", "Matches a regular expression"],
];

const REPLY_PLACES: Choices<ReplyPlace> = [
  ["same", "Where it was asked"],
  ["thread", "In a thread"],
  ["channel", "In the channel"],
];

const THREAD_MODES: Choices<ThreadMode> = [
  ["mention", "Only mentions"],
  ["after_mention", "Every message after a mention"],
  ["after_reply", "Every message after any start"],
  ["all", "Every message"],
  ["never", "Never"],
];

/** Only what the choice itself does not say. */
const THREAD_HELP: Readonly<Partial<Record<ThreadMode, string>>> = {
  after_mention:
    "Only a mention starts it. If replies are on, a reply to the bot gets one answer.",
  after_reply: "Mentions, replies, and keywords can start it.",
};

const FOLLOW_SECONDS = [0, 300, 900, 1800, 3600, 21_600, 86_400, 604_800];

const STATUSES = [
  ["processing", "Reaction while answering"],
  ["completed", "Reaction when answered"],
  ["failed", "Reaction when it failed"],
] as const;

const LIST = new Intl.ListFormat("en", { type: "conjunction" });

interface EditorProps {
  readonly rules: Rules;
  readonly disabled: boolean;
  readonly onChange: (change: Partial<Rules>) => void;
}

interface ScopeProps extends EditorProps {
  readonly provider: "discord" | "slack";
  /** The rules of every channel, which alone cover direct messages. */
  readonly base: boolean;
}

/** What most people set: whether, to what, and where the bot answers. */
function MainGroup({ rules, provider, base, disabled, onChange }: ScopeProps) {
  const answers = !rules.receive_only;
  const { threads } = rules;
  const follows = threads === "after_mention" || threads === "after_reply";
  const picked = picks(rules, provider, base);
  return (
    <SettingsGroup>
      <SwitchRow
        label="Answer automatically"
        description={
          picked.length === 0 ? (
            <span role="status" className="text-warning">
              {answers
                ? "Nothing starts an answer yet. Pick a preset, a trigger, or a keyword."
                : "Nothing is kept yet. Pick a preset, a trigger, or a keyword."}
            </span>
          ) : answers ? (
            `Answers ${LIST.format(picked)}.`
          ) : (
            `Off. Keeps ${LIST.format(picked)} as context only.`
          )
        }
        checked={answers}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ receive_only: !checked });
        }}
      />
      <ChoiceRow
        label="Preset"
        value={presetOf(rules)}
        choices={PRESETS.map(({ id, label }) => [id, label] as const)}
        unset="Custom"
        disabled={disabled}
        onChange={(id) => {
          const preset = PRESETS.find((entry) => entry.id === id);
          if (preset !== undefined) onChange(preset.rules);
        }}
      />
      {answers ? (
        <ChoiceRow
          label="Where to answer"
          description={
            provider === "discord" && rules.reply === "thread"
              ? "A new thread opens right away, before the answer is ready, and stays even if the answer fails."
              : undefined
          }
          value={rules.reply}
          choices={REPLY_PLACES}
          disabled={disabled}
          onChange={(reply) => {
            onChange({ reply });
          }}
        />
      ) : null}
      <ChoiceRow
        label="In threads"
        description={
          !rules.mention &&
          (threads === "mention" ||
            (threads === "after_mention" && !rules.replied))
            ? "Nothing counts there while mentions are off."
            : !answers && follows
              ? "Only what starts a conversation is kept."
              : THREAD_HELP[threads]
        }
        value={threads}
        choices={THREAD_MODES}
        disabled={disabled}
        onChange={(mode) => {
          onChange({ threads: mode });
        }}
      />
      {answers && follows ? (
        <ChoiceRow
          label="Keep answering in a thread for"
          value={rules.thread_follow}
          choices={numberChoices(
            FOLLOW_SECONDS,
            rules.thread_follow,
            (value) => (value === 0 ? "No limit" : duration(value)),
          )}
          disabled={disabled}
          onChange={(seconds) => {
            onChange({ thread_follow: seconds });
          }}
        />
      ) : null}
    </SettingsGroup>
  );
}

/** The words that pick a message, and how they are looked for. */
function KeywordRows({ rules, disabled, onChange }: EditorProps) {
  const field = useRef<HTMLInputElement>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const { keywords } = rules;
  const match = (change: Partial<Rules>) => {
    const refused = keywordsProblem({ ...rules, ...change });
    setProblem(refused);
    if (refused === null) onChange(change);
  };
  return (
    <>
      <TextRow
        ref={field}
        label="Add a keyword"
        help="Press Enter to add it."
        value=""
        placeholder={rules.match_mode === "regex" ? "Expression" : "Keyword"}
        maxLength={200}
        disabled={disabled}
        onCommit={(typed) => {
          const next = [...keywords, typed.trim()];
          const refused = keywordsProblem({ ...rules, keywords: next });
          if (refused === null) {
            setProblem(null);
            onChange({ keywords: next });
          }
          return refused;
        }}
      />
      {keywords.length === 0 ? null : (
        <ul aria-label="Keywords" className="flex flex-wrap gap-2 px-3 py-1">
          {keywords.map((keyword) => (
            <li key={keyword} className="flex max-w-full min-w-0">
              <Button
                variant="outline"
                size="sm"
                aria-label={`Remove keyword ${keyword}`}
                title={keyword}
                disabled={disabled}
                onClick={() => {
                  setProblem(null);
                  onChange({
                    keywords: keywords.filter((entry) => entry !== keyword),
                  });
                  // The button leaves with its keyword.
                  field.current?.focus();
                }}
                className="max-w-full min-w-0 shrink"
              >
                <span className="truncate">{keyword}</span>
                <XIcon aria-hidden="true" className="size-4 shrink-0" />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <ChoiceRow
        label="A message matches when it"
        value={rules.match_mode}
        choices={MATCH_MODES}
        disabled={disabled}
        onChange={(mode) => {
          match({ match_mode: mode });
        }}
      />
      <SwitchRow
        label="Match upper and lower case"
        checked={rules.case_sensitive}
        disabled={disabled}
        onChange={(checked) => {
          match({ case_sensitive: checked });
        }}
      />
      {problem === null ? null : (
        <div className="px-3 py-1">
          <Problem>{`Not changed. ${problem}`}</Problem>
        </div>
      )}
    </>
  );
}

/** The bot's signs in the platform: typing, reactions, and thread copies. */
function ReplyRows({
  rules,
  provider,
  disabled,
  onChange,
}: EditorProps & { readonly provider: "discord" | "slack" }) {
  return (
    <>
      {provider === "slack" && rules.reply !== "channel" ? (
        <SwitchRow
          label="Also show thread answers in the channel"
          checked={rules.broadcast}
          disabled={disabled}
          onChange={(broadcast) => {
            onChange({ broadcast });
          }}
        />
      ) : null}
      <SwitchRow
        label="Show the bot typing"
        description={
          provider === "slack"
            ? "A status in threads, with steps for longer answers where Slack supports them. Elsewhere, a short message that the answer replaces."
            : undefined
        }
        checked={rules.typing}
        disabled={disabled}
        onChange={(typing) => {
          onChange({ typing });
        }}
      />
      {STATUSES.map(([key, label]) => (
        <TextRow
          key={key}
          label={label}
          value={rules[key]}
          placeholder={provider === "slack" ? "Emoji name" : "Emoji"}
          maxLength={128}
          disabled={disabled}
          onCommit={(typed) => {
            const emoji = emojiName(typed, provider);
            const refused =
              emojiProblem(emoji, provider) ??
              (emoji !== "" &&
              STATUSES.some(
                ([other]) => other !== key && rules[other] === emoji,
              )
                ? "Each status needs its own emoji."
                : null);
            if (refused === null) onChange({ ...rules, [key]: emoji });
            return refused;
          }}
        />
      ))}
    </>
  );
}

/**
 * The details, each behind a row that sums it up. What picks messages also
 * decides what is kept without an answer, so it stays while answers are off.
 */
function MoreGroup({
  rules,
  config,
  provider,
  base,
  disabled,
  onChange,
}: ScopeProps & { readonly config: ChannelConfig }) {
  const answers = !rules.receive_only;
  const { keywords, threads } = rules;
  const follows =
    threads === "after_mention" ||
    threads === "after_reply" ||
    (threads !== "all" && !rules.all && rules.channel_follow > 0);
  const signs =
    rules.broadcast ||
    rules.typing ||
    STATUSES.some(([key]) => rules[key] !== "");

  return (
    <SettingsGroup>
      <Expander label="Triggers">
        <SwitchRow
          label="Mentions of the bot"
          checked={rules.mention}
          disabled={disabled}
          onChange={(mention) => {
            onChange({ mention });
          }}
        />
        <SwitchRow
          label="Replies to the bot"
          description={
            provider !== "slack"
              ? undefined
              : threads === "mention" || threads === "never"
                ? "No effect on Slack with the current thread choice."
                : "Slack has these only in threads."
          }
          checked={rules.replied}
          disabled={disabled}
          onChange={(replied) => {
            onChange({ replied });
          }}
        />
        <SwitchRow
          label="Every channel message"
          checked={rules.all}
          disabled={disabled}
          onChange={(all) => {
            onChange({ all });
          }}
        />
        {base ? (
          <SwitchRow
            label="Direct messages"
            description={
              rules.dm && !config.all_users && config.users.length === 0
                ? "Add people by their user ID first. Roles do not count here."
                : undefined
            }
            checked={rules.dm}
            disabled={disabled}
            onChange={(dm) => {
              onChange({ dm });
            }}
          />
        ) : null}
        <SwitchRow
          label="Skip messages to someone else"
          checked={rules.ignore_others}
          disabled={disabled}
          onChange={(checked) => {
            onChange({ ignore_others: checked });
          }}
        />
        {answers ? (
          <SwitchRow
            label="Mentions by other bots"
            description={
              !rules.mention
                ? "No effect while mentions are off."
                : rules.read_bots || rules.read_webhooks
                  ? "Never your other bots connected here."
                  : "No effect until other bots are read, under Context."
            }
            checked={rules.answer_bots}
            disabled={disabled}
            onChange={(checked) => {
              onChange({ answer_bots: checked });
            }}
          />
        ) : null}
      </Expander>
      <Expander
        label="Keywords"
        value={keywords.length === 0 ? "None" : String(keywords.length)}
        // This preset does nothing before its first keyword.
        needed={keywords.length === 0 && presetOf(rules) === "keywords"}
      >
        <KeywordRows rules={rules} disabled={disabled} onChange={onChange} />
      </Expander>
      {answers && (!rules.all || follows) ? (
        <Expander
          label="Follow-ups"
          value={
            rules.all
              ? undefined
              : rules.channel_follow === 0
                ? "Off in the channel"
                : duration(rules.channel_follow)
          }
        >
          {rules.all ? null : (
            <ChoiceRow
              label="Keep answering in the channel for"
              description="After an answer, without a new mention."
              value={rules.channel_follow}
              choices={numberChoices(
                FOLLOW_SECONDS,
                rules.channel_follow,
                (value) => (value === 0 ? "Off" : duration(value)),
              )}
              disabled={disabled}
              onChange={(seconds) => {
                onChange({ channel_follow: seconds });
              }}
            />
          )}
          {follows ? (
            <SwitchRow
              label="Only the person who started it"
              checked={rules.initiator_only}
              disabled={disabled}
              onChange={(checked) => {
                onChange({ initiator_only: checked });
              }}
            />
          ) : null}
        </Expander>
      ) : null}
      {answers ? (
        <Expander label="Reply details" value={signs ? "On" : "Off"}>
          <ReplyRows
            rules={rules}
            provider={provider}
            disabled={disabled}
            onChange={onChange}
          />
        </Expander>
      ) : null}
      {answers ? (
        <SwitchRow
          label="Use app tools"
          description="People with access can ask the bot to view screens and files or run commands, within connected tool scopes and subject to normal approvals."
          checked={rules.app_tools}
          disabled={disabled}
          onChange={(app_tools) => {
            onChange({ app_tools });
          }}
        />
      ) : null}
      <Expander label="Context" value={contextSummary(rules)}>
        <ContextRows
          rules={rules}
          provider={provider}
          everyone={config.all_users}
          disabled={disabled}
          onChange={onChange}
        />
      </Expander>
      {answers ? (
        <Expander label="Memory and profile" value={sharingSummary(rules)}>
          <MemoryRows
            rules={rules}
            config={config}
            provider={provider}
            base={base}
            disabled={disabled}
            onChange={onChange}
          />
        </Expander>
      ) : null}
    </SettingsGroup>
  );
}

/**
 * Gives a channel rules of its own by its ID, where every channel but the
 * blocked ones is open and so none is listed.
 */
function AddRoomRow({
  config,
  provider,
  disabled,
  onAdd,
}: {
  readonly config: ChannelConfig;
  readonly provider: "discord" | "slack";
  readonly disabled: boolean;
  /** Told a channel that is open, with or without rules of its own. */
  readonly onAdd: (room: string) => void;
}) {
  const [added, setAdded] = useState<string | null>(null);
  return (
    <>
      <TextRow
        label="Channel ID"
        help="Press Enter. It starts with the rules for all channels."
        value=""
        placeholder={provider === "slack" ? "C0123456789" : "Channel ID"}
        maxLength={200}
        disabled={disabled}
        onCommit={(typed) => {
          const { ids, bad } = readIds(provider, "rooms", typed);
          const [room] = ids;
          setAdded(null);
          if (bad !== null) {
            return `“${bad}” is not a ${PROVIDERS[provider]} channel ID.`;
          }
          if (room === undefined || ids.length > 1) {
            return "Enter one channel ID.";
          }
          if (!allowsRoom(config, room)) {
            return "This channel is blocked on the Access tab.";
          }
          if (
            config.overrides[room] === undefined &&
            Object.keys(config.overrides).length >= MAX_IDS
          ) {
            return `Up to ${String(MAX_IDS)} channels can have their own rules.`;
          }
          setAdded(room);
          onAdd(room);
          return null;
        }}
      />
      <p
        role="status"
        className="
          px-3 py-1 text-sm wrap-break-word text-muted-foreground
          empty:py-0
        "
      >
        {added !== null && config.overrides[added] !== undefined
          ? `${added} has its own rules. Choose it above, under “Rules for”.`
          : ""}
      </p>
    </>
  );
}

/**
 * When and where the bot of a Discord or Slack connection answers: the rules
 * of every channel, channels with rules of their own, and a test. Shows the
 * main choices and keeps the details closed. Renders a section for a
 * `SettingsPage`, and nothing for webhooks. Every valid change
 * is reported at once and expected back in `config`; one the engine would
 * refuse is explained and never reported. Key it by the connection.
 */
export function ChannelRules({
  config,
  onChange,
  test,
  disabled,
}: {
  readonly config: ChannelConfig;
  readonly onChange: (config: ChannelConfig) => void;
  /** Asks the engine about the saved rules; absent while it cannot. */
  readonly test?: ((message: Incoming) => Promise<Decision>) | undefined;
  readonly disabled: boolean;
}) {
  /** The channel whose rules are shown; empty is all of them. */
  const [chosen, setChosen] = useState("");
  const { provider, overrides } = config;
  if (!isChat(provider)) return null;
  // With every channel open, only those with their own rules are known. One
  // that just lost them stays until another is chosen.
  const rooms = config.all_rooms
    ? [
        ...new Set([
          ...Object.keys(overrides),
          ...(chosen === "" ? [] : [chosen]),
        ]),
      ].filter((id) => allowsRoom(config, id))
    : config.rooms;
  const ownCount = Object.keys(overrides).length;

  const room = rooms.includes(chosen) ? chosen : "";
  const own = room === "" ? undefined : overrides[room];
  const rules = room === "" ? config.rules : own;
  const save = (next: Rules) => {
    onChange(
      room === ""
        ? { ...config, rules: next }
        : { ...config, overrides: { ...overrides, [room]: next } },
    );
  };
  const change = (part: Partial<Rules>) => {
    if (rules !== undefined) save(changed(rules, part, provider));
  };

  return (
    <SettingsSection id="channel-rules">
      {rooms.length === 0 ? null : (
        <SettingsGroup>
          <ChoiceRow
            label="Rules for"
            description={
              room === ""
                ? undefined
                : own === undefined
                  ? "Uses the rules for all channels."
                  : "Has its own rules."
            }
            value={room}
            choices={[
              ["", "All channels"],
              ...rooms.map(
                (id) =>
                  [
                    id,
                    overrides[id] === undefined ? id : `${id} (own rules)`,
                  ] as const,
              ),
            ]}
            action={
              room === "" ? null : (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={disabled}
                  onClick={() => {
                    if (own === undefined) {
                      save(config.rules);
                      return;
                    }
                    onChange({
                      ...config,
                      overrides: Object.fromEntries(
                        Object.entries(overrides).filter(([id]) => id !== room),
                      ),
                    });
                  }}
                >
                  {own === undefined ? "Set own rules" : "Remove own rules"}
                </Button>
              )
            }
            disabled={false}
            onChange={setChosen}
          />
        </SettingsGroup>
      )}
      {rules === undefined ? null : (
        <MainGroup
          rules={rules}
          provider={provider}
          base={room === ""}
          disabled={disabled}
          onChange={change}
        />
      )}
      {rules === undefined ? null : (
        <MoreGroup
          // Text typed for one channel never lands in another.
          key={room}
          rules={rules}
          config={config}
          provider={provider}
          base={room === ""}
          disabled={disabled}
          onChange={change}
        />
      )}
      <SettingsGroup>
        {config.all_rooms ? (
          <Expander
            label="Own rules for a channel"
            value={ownCount === 0 ? "None" : String(ownCount)}
          >
            <AddRoomRow
              config={config}
              provider={provider}
              disabled={disabled}
              onAdd={(id) => {
                setChosen(id);
                if (overrides[id] === undefined) {
                  onChange({
                    ...config,
                    overrides: { ...overrides, [id]: config.rules },
                  });
                }
              }}
            />
          </Expander>
        ) : null}
        <Expander id="channel-tester" label="Try a message">
          <ChannelTester config={config} provider={provider} test={test} />
        </Expander>
      </SettingsGroup>
    </SettingsSection>
  );
}
