import { XIcon } from "lucide-react";
import { useRef, useState } from "react";

import { listFormat, t, type PlainKey } from "../../i18n";
import {
  Button,
  ConfirmButton,
  SettingsGroup,
  SettingsSection,
} from "../../ui";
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
import { ChoiceRow, numberChoices, SwitchRow, TextRow } from "./ChannelRows";
import {
  allowsRoom,
  isChat,
  MAX_IDS,
  providerName,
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

/** The values a select offers, each with the key of its text. */
type KeyedChoices<T> = readonly (readonly [T, PlainKey])[];

const MATCH_MODES: KeyedChoices<MatchMode> = [
  ["contains", "channelRules.keywords.match.contains"],
  ["starts", "channelRules.keywords.match.starts"],
  ["exact", "channelRules.keywords.match.exact"],
  ["regex", "channelRules.keywords.match.regex"],
];

const REPLY_PLACES: KeyedChoices<ReplyPlace> = [
  ["same", "channelRules.place.same"],
  ["thread", "channelRules.place.thread"],
  ["channel", "channelRules.place.channel"],
];

const THREAD_MODES: KeyedChoices<ThreadMode> = [
  ["mention", "channelRules.threads.mention"],
  ["after_mention", "channelRules.threads.afterMention"],
  ["after_reply", "channelRules.threads.afterReply"],
  ["all", "channelRules.threads.all"],
  ["never", "channelRules.threads.never"],
];

const FOLLOW_SECONDS = [0, 300, 900, 1800, 3600, 21_600, 86_400, 604_800];

const STATUSES = [
  ["processing", "channelRules.reply.processing"],
  ["completed", "channelRules.reply.completed"],
  ["failed", "channelRules.reply.failed"],
] as const;

const formatList = listFormat({ type: "conjunction" });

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
        label={t("channelRules.answer")}
        description={
          picked.length === 0 ? (
            <span role="status" className="text-warning">
              {answers
                ? t("channelRules.answer.nothing")
                : t("channelRules.answer.nothingKept")}
            </span>
          ) : (
            t(answers ? "channelRules.answer.on" : "channelRules.answer.off", {
              list: formatList(picked),
            })
          )
        }
        checked={answers}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ receive_only: !checked });
        }}
      />
      <ChoiceRow
        label={t("channelRules.preset")}
        value={presetOf(rules)}
        choices={PRESETS.map(({ id, label }) => [id, t(label)] as const)}
        unset={t("channelRules.preset.custom")}
        disabled={disabled}
        onChange={(id) => {
          const preset = PRESETS.find((entry) => entry.id === id);
          if (preset !== undefined) onChange(preset.rules);
        }}
      />
      {answers ? (
        <ChoiceRow
          label={t("channelRules.place")}
          value={rules.reply}
          choices={REPLY_PLACES.map(([id, label]) => [id, t(label)] as const)}
          disabled={disabled}
          onChange={(reply) => {
            onChange({ reply });
          }}
        />
      ) : null}
      <ChoiceRow
        label={t("channelRules.threads")}
        description={
          !rules.mention &&
          (threads === "mention" ||
            (threads === "after_mention" && !rules.replied))
            ? t("channelRules.threads.noEffect")
            : undefined
        }
        value={threads}
        choices={THREAD_MODES.map(([id, label]) => [id, t(label)] as const)}
        disabled={disabled}
        onChange={(mode) => {
          onChange({ threads: mode });
        }}
      />
      {answers && follows ? (
        <ChoiceRow
          label={t("channelRules.threads.follow")}
          value={rules.thread_follow}
          choices={numberChoices(
            FOLLOW_SECONDS,
            rules.thread_follow,
            (value) =>
              value === 0
                ? t("channelRules.threads.follow.always")
                : duration(value),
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
  /** The rules that the last choice would have made, were they possible. */
  const [refused, setRefused] = useState<Rules | null>(null);
  const problem = refused === null ? null : keywordsProblem(refused);
  const { keywords } = rules;
  const match = (change: Partial<Rules>) => {
    const next = { ...rules, ...change };
    if (keywordsProblem(next) === null) {
      setRefused(null);
      onChange(change);
    } else {
      setRefused(next);
    }
  };
  return (
    <>
      <TextRow
        ref={field}
        label={t("channelRules.keywords.add")}
        value=""
        placeholder={t(
          rules.match_mode === "regex"
            ? "channelRules.keywords.expression"
            : "channelRules.keywords.keyword",
        )}
        maxLength={200}
        disabled={disabled}
        onCommit={(typed) => {
          const change = { keywords: [...keywords, typed.trim()] };
          const next = { ...rules, ...change };
          if (keywordsProblem(next) !== null) {
            return () => keywordsProblem(next) ?? "";
          }
          setRefused(null);
          onChange(change);
          return null;
        }}
      />
      {keywords.length === 0 ? null : (
        <ul
          aria-label={t("channelRules.keywords")}
          className="flex flex-wrap gap-2 px-3 py-1"
        >
          {keywords.map((keyword) => (
            <li key={keyword} className="flex max-w-full min-w-0">
              <Button
                variant="outline"
                size="sm"
                aria-label={t("channelRules.keywords.remove", { keyword })}
                title={keyword}
                disabled={disabled}
                onClick={() => {
                  setRefused(null);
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
        label={t("channelRules.keywords.match")}
        value={rules.match_mode}
        choices={MATCH_MODES.map(([id, label]) => [id, t(label)] as const)}
        disabled={disabled}
        onChange={(mode) => {
          match({ match_mode: mode });
        }}
      />
      <SwitchRow
        label={t("channelRules.keywords.case")}
        checked={rules.case_sensitive}
        disabled={disabled}
        onChange={(checked) => {
          match({ case_sensitive: checked });
        }}
      />
      {problem === null ? null : (
        <div className="px-3 py-1">
          <Problem>{t("channelRules.keywords.refused", { problem })}</Problem>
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
          label={t("channelRules.reply.broadcast")}
          checked={rules.broadcast}
          disabled={disabled}
          onChange={(broadcast) => {
            onChange({ broadcast });
          }}
        />
      ) : null}
      <SwitchRow
        label={t("channelRules.reply.typing")}
        checked={rules.typing}
        disabled={disabled}
        onChange={(typing) => {
          onChange({ typing });
        }}
      />
      {STATUSES.map(([key, label]) => (
        <TextRow
          key={key}
          label={t(label)}
          value={rules[key]}
          placeholder={t(
            provider === "slack"
              ? "channelRules.reply.emojiName"
              : "channelRules.reply.emoji",
          )}
          maxLength={128}
          disabled={disabled}
          onCommit={(typed) => {
            const emoji = emojiName(typed, provider);
            if (emojiProblem(emoji, provider) !== null) {
              return () => emojiProblem(emoji, provider) ?? "";
            }
            if (
              emoji !== "" &&
              STATUSES.some(
                ([other]) => other !== key && rules[other] === emoji,
              )
            ) {
              return () => t("channelRules.reply.emojiTwice");
            }
            onChange({ ...rules, [key]: emoji });
            return null;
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
      <Expander label={t("channelRules.triggers")}>
        <SwitchRow
          label={t("channelRules.triggers.mention")}
          checked={rules.mention}
          disabled={disabled}
          onChange={(mention) => {
            onChange({ mention });
          }}
        />
        <SwitchRow
          label={t("channelRules.triggers.reply")}
          description={
            provider === "slack" &&
            (threads === "mention" || threads === "never")
              ? t("channelRules.triggers.reply.noEffect")
              : undefined
          }
          checked={rules.replied}
          disabled={disabled}
          onChange={(replied) => {
            onChange({ replied });
          }}
        />
        <SwitchRow
          label={t("channelRules.triggers.all")}
          checked={rules.all}
          disabled={disabled}
          onChange={(all) => {
            onChange({ all });
          }}
        />
        {base ? (
          <SwitchRow
            label={t("channelRules.direct")}
            description={
              rules.dm && !config.all_users && config.users.length === 0
                ? t("channelRules.direct.needsUsers")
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
          label={t("channelRules.triggers.others")}
          checked={rules.ignore_others}
          disabled={disabled}
          onChange={(checked) => {
            onChange({ ignore_others: checked });
          }}
        />
        {answers ? (
          <SwitchRow
            label={t("channelRules.triggers.bots")}
            description={
              !rules.mention
                ? t("channelRules.triggers.bots.noMentions")
                : rules.read_bots || rules.read_webhooks
                  ? undefined
                  : t("channelRules.triggers.bots.notRead")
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
        label={t("channelRules.keywords")}
        value={
          keywords.length === 0
            ? t("channelRules.none")
            : String(keywords.length)
        }
        // This preset does nothing before its first keyword.
        needed={keywords.length === 0 && presetOf(rules) === "keywords"}
      >
        <KeywordRows rules={rules} disabled={disabled} onChange={onChange} />
      </Expander>
      {answers && (!rules.all || follows) ? (
        <Expander
          label={t("channelRules.follow")}
          value={
            rules.all
              ? undefined
              : rules.channel_follow === 0
                ? t("channelRules.follow.off")
                : duration(rules.channel_follow)
          }
        >
          {rules.all ? null : (
            <ChoiceRow
              label={t("channelRules.follow.channel")}
              value={rules.channel_follow}
              choices={numberChoices(
                FOLLOW_SECONDS,
                rules.channel_follow,
                (value) =>
                  value === 0 ? t("channelRules.off") : duration(value),
              )}
              disabled={disabled}
              onChange={(seconds) => {
                onChange({ channel_follow: seconds });
              }}
            />
          )}
          {follows ? (
            <SwitchRow
              label={t("channelRules.follow.initiator")}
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
        <Expander
          label={t("channelRules.reply")}
          value={t(signs ? "channelRules.on" : "channelRules.off")}
        >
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
          label={t("channelRules.appTools")}
          checked={rules.app_tools}
          disabled={disabled}
          onChange={(app_tools) => {
            onChange({ app_tools });
          }}
        />
      ) : null}
      <Expander label={t("channelRules.context")} value={contextSummary(rules)}>
        <ContextRows rules={rules} disabled={disabled} onChange={onChange} />
      </Expander>
      {answers ? (
        <Expander
          label={t("channelRules.memory")}
          value={sharingSummary(rules)}
        >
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
        label={t("channelRules.channelId")}
        value=""
        placeholder={
          provider === "slack" ? "C0123456789" : t("channelRules.channelId")
        }
        maxLength={200}
        disabled={disabled}
        onCommit={(typed) => {
          const { ids, bad } = readIds(provider, "rooms", typed);
          const [room] = ids;
          setAdded(null);
          if (bad !== null) {
            return () =>
              t("channelRules.own.notId", {
                id: bad,
                provider: providerName(provider),
              });
          }
          if (room === undefined || ids.length > 1) {
            return () => t("channelRules.own.one");
          }
          if (!allowsRoom(config, room)) {
            return () => t("channelRules.own.blocked");
          }
          if (
            config.overrides[room] === undefined &&
            Object.keys(config.overrides).length >= MAX_IDS
          ) {
            return () => t("channelRules.own.tooMany", { max: MAX_IDS });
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
          ? t("channelRules.own.added", { id: added })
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
            label={t("channelRules.scope")}
            value={room}
            choices={[
              ["", t("channelRules.allChannels")],
              ...rooms.map(
                (id) =>
                  [
                    id,
                    overrides[id] === undefined
                      ? id
                      : t("channelRules.scope.own", { id }),
                  ] as const,
              ),
            ]}
            action={
              room === "" ? null : (
                <ConfirmButton
                  size="sm"
                  variant="secondary"
                  disabled={disabled}
                  subject={own}
                  instant={own === undefined}
                  onConfirm={() => {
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
                  {own === undefined
                    ? t("channelRules.scope.set")
                    : t("channelRules.scope.remove")}
                </ConfirmButton>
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
            label={t("channelRules.own")}
            value={ownCount === 0 ? t("channelRules.none") : String(ownCount)}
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
        <Expander id="channel-tester" label={t("channelRules.test")}>
          <ChannelTester config={config} provider={provider} test={test} />
        </Expander>
      </SettingsGroup>
    </SettingsSection>
  );
}
