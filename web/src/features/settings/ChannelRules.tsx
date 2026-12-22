import { XIcon } from "lucide-react";
import { useId, useRef, useState, type ReactNode, type Ref } from "react";

import {
  Button,
  Checkbox,
  cn,
  Input,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  Switch,
  Textarea,
} from "../../ui";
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
  MAX_CONTEXT,
  RequestError,
  type ChannelConfig,
  type Decision,
  type Incoming,
  type MatchMode,
  type Provider,
  type ReplyPlace,
  type Rules,
  type ThreadMode,
} from "./channels";
import { Expander } from "./Expander";
import { Problem } from "./Problem";

/** The values a select offers, each with its text. */
type Choices<T> = readonly (readonly [T, string])[];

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
  after_mention: "Replies and keywords do not start it.",
  after_reply: "Mentions, replies, and keywords can start it.",
};

const FOLLOW_SECONDS = [0, 300, 900, 1800, 3600, 21_600, 86_400, 604_800];
const RETENTION_SECONDS = [0, 3600, 86_400, 604_800, 2_592_000];
const CONTEXT_COUNTS = [0, 5, 10, 20, 30, MAX_CONTEXT];

const STATUSES = [
  ["processing", "Reaction while answering"],
  ["completed", "Reaction when answered"],
  ["failed", "Reaction when it failed"],
] as const;

const LIST = new Intl.ListFormat("en", { type: "conjunction" });

/** `values` and the current one, in order, each with its text. */
function numberChoices(
  values: readonly number[],
  current: number,
  text: (value: number) => string,
): Choices<number> {
  return [...new Set([...values, current])]
    .sort((a, b) => a - b)
    .map((value) => [value, text(value)]);
}

function SwitchRow({
  label,
  description,
  checked,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly description?: ReactNode;
  readonly checked: boolean;
  readonly disabled: boolean;
  readonly onChange: (checked: boolean) => void;
}) {
  return (
    <SettingsRow
      label={label}
      description={description}
      control={
        <Switch
          label={label}
          checked={checked}
          disabled={disabled}
          onCheckedChange={onChange}
        />
      }
    />
  );
}

/**
 * One choice of a few; `unset` names a current value none of them is, and
 * `action` goes beside it.
 */
function ChoiceRow<T extends string | number>({
  label,
  description,
  value,
  choices,
  unset,
  action,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly description?: ReactNode;
  readonly value: T | null;
  readonly choices: Choices<T>;
  readonly unset?: string;
  readonly action?: ReactNode;
  readonly disabled: boolean;
  readonly onChange: (value: T) => void;
}) {
  return (
    <SettingsRow
      label={label}
      description={description}
      control={
        <>
          <SettingsSelect
            aria-label={label}
            value={value ?? ""}
            disabled={disabled}
            onChange={(event) => {
              const picked = choices.find(
                ([choice]) => String(choice) === event.target.value,
              );
              if (picked !== undefined) onChange(picked[0]);
            }}
          >
            {choices.map(([choice, text]) => (
              <option key={choice} value={choice}>
                {text}
              </option>
            ))}
            {value === null ? (
              <option value="" disabled>
                {unset}
              </option>
            ) : null}
          </SettingsSelect>
          {action}
        </>
      }
    />
  );
}

/**
 * A short text, saved on Enter or when focus leaves it; Escape drops what
 * was typed. Refused text stays in the field with the reason under the label.
 */
function TextRow({
  ref,
  label,
  help,
  value,
  placeholder,
  maxLength,
  disabled,
  onCommit,
}: {
  readonly ref?: Ref<HTMLInputElement>;
  readonly label: string;
  readonly help?: string;
  readonly value: string;
  readonly placeholder: string;
  readonly maxLength: number;
  readonly disabled: boolean;
  /** Takes the text, or tells why not. */
  readonly onCommit: (typed: string) => string | null;
}) {
  const noteId = useId();
  /** The unsaved text; null while the field shows the saved one. */
  const [draft, setDraft] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const edit = (text: string | null) => {
    setDraft(text);
    setProblem(null);
  };
  const save = () => {
    if (draft === null || disabled) return;
    const refused = draft.trim() === value ? null : onCommit(draft);
    if (refused === null) edit(null);
    else setProblem(refused);
  };
  return (
    <SettingsRow
      label={label}
      description={
        problem !== null ? (
          <span id={noteId} role="alert" className="text-destructive">
            {problem}
          </span>
        ) : help === undefined ? undefined : (
          <span id={noteId}>{help}</span>
        )
      }
      control={
        <Input
          ref={ref}
          aria-label={label}
          aria-invalid={problem !== null}
          aria-describedby={
            problem === null && help === undefined ? undefined : noteId
          }
          data-settings-escape={draft === null ? undefined : ""}
          value={draft ?? value}
          placeholder={placeholder}
          maxLength={maxLength}
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="done"
          disabled={disabled}
          onChange={(event) => {
            edit(event.target.value);
          }}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing) return;
            if (event.key === "Enter") {
              event.preventDefault();
              save();
            } else if (event.key === "Escape" && draft !== null) {
              event.preventDefault();
              edit(null);
            }
          }}
          onBlur={save}
        />
      }
    />
  );
}

interface EditorProps {
  readonly rules: Rules;
  readonly disabled: boolean;
  readonly onChange: (change: Partial<Rules>) => void;
}

interface ScopeProps extends EditorProps {
  readonly provider: Provider;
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
          (threads === "mention" || threads === "after_mention")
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
}: EditorProps & { readonly provider: Provider }) {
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
            ? "A status in threads. Elsewhere, a short message that the answer replaces."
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

/** What answers may use besides the conversation, and who then sees it. */
function PrivateRows({
  rules,
  provider,
  users,
  disabled,
  onChange,
}: EditorProps & {
  readonly provider: Provider;
  /** How many people are allowed by their own ID. */
  readonly users: number;
}) {
  const slack = provider === "slack";
  const id = slack ? "member ID" : "user ID";
  return (
    <>
      <p className="px-3 py-1 text-sm text-muted-foreground">
        {`Answers may give this away to everyone in the conversation. It is used only for people listed by their ${id}.${slack ? "" : " A role is not enough."}`}
      </p>
      {users === 0 ? (
        <p className="px-3 py-1 text-sm text-warning">
          {`No one is listed by ${id} yet, so nothing is used. Add people on the Access tab.`}
        </p>
      ) : null}
      <SwitchRow
        label="Use the bot’s memory"
        description="The bot’s own notes, only to read."
        checked={rules.memory}
        disabled={disabled}
        onChange={(memory) => {
          onChange({ memory });
        }}
      />
      <SwitchRow
        label="Use your profile"
        description="What all your bots know about you, only to read."
        checked={rules.user_profile}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ user_profile: checked });
        }}
      />
    </>
  );
}

/**
 * The details, each behind a row that sums it up. What picks messages also
 * decides what is kept without an answer, so it stays while answers are off.
 */
function MoreGroup({
  rules,
  provider,
  base,
  users,
  disabled,
  onChange,
}: ScopeProps & {
  /** How many people are allowed by their own ID. */
  readonly users: number;
}) {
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
  let shared = "Off";
  if (rules.memory) shared = rules.user_profile ? "Both" : "Memory";
  else if (rules.user_profile) shared = "Profile";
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
              : threads === "after_reply" || threads === "all"
                ? "Slack has these only in threads."
                : "No effect on Slack with the current thread choice."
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
              rules.dm && users === 0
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
      <Expander
        label="Context"
        value={
          answers
            ? rules.context === 0
              ? "None"
              : `Up to ${String(rules.context)} messages`
            : rules.retention === 0
              ? "Others not kept"
              : duration(rules.retention)
        }
      >
        {answers ? (
          <ChoiceRow
            label="Messages the bot reads first"
            value={rules.context}
            choices={numberChoices(CONTEXT_COUNTS, rules.context, (value) =>
              value === 0 ? "None" : `Up to ${String(value)}`,
            )}
            disabled={disabled}
            onChange={(context) => {
              onChange({ context });
            }}
          />
        ) : null}
        <ChoiceRow
          label="Keep other messages for"
          description="Messages that start nothing, stored on your engine as context."
          value={rules.retention}
          choices={numberChoices(RETENTION_SECONDS, rules.retention, (value) =>
            value === 0 ? "Don’t keep" : duration(value),
          )}
          disabled={disabled}
          onChange={(retention) => {
            onChange({ retention });
          }}
        />
      </Expander>
      {answers ? (
        <Expander label="Memory and profile" value={shared}>
          <PrivateRows
            rules={rules}
            provider={provider}
            users={users}
            disabled={disabled}
            onChange={onChange}
          />
        </Expander>
      ) : null}
    </SettingsGroup>
  );
}

/** What the engine's decision codes mean. */
const REASONS: Readonly<Record<string, string>> = {
  dm: "It is a direct message.",
  mention: "It mentions the bot.",
  reply: "It replies to the bot.",
  keyword: "It matches a keyword.",
  all: "Every message here is answered.",
  follow: "It goes on with a conversation.",
  receive_only: "Automatic answers are off.",
  disabled: "The connection is off.",
  invalid: "The message is not complete.",
  self: "The bot sent it.",
  unauthorized: "This person or place is not allowed.",
  threads_off: "Threads are never answered.",
  other_mention: "It is meant for someone else.",
  other_bot: "Another bot is in this conversation.",
  unmatched: "Nothing in it starts an answer.",
};

/** The decision in words; a code unknown here is left out, never shown. */
function outcome({ action, reason, thread }: Decision, sent: Incoming): string {
  const known = REASONS[reason];
  const why = known === undefined ? "" : ` ${known}`;
  if (action === "ignore") return `No answer.${why}`;
  if (action === "store") {
    return `No answer, but the message is kept as context.${why}`;
  }
  const place =
    thread === null
      ? sent.dm
        ? "in the direct message"
        : "in the channel"
      : thread === sent.id
        ? "in a new thread"
        : "in the same thread";
  return `The bot answers ${place}.${why}`;
}

function testFailure(error: unknown): string {
  switch (error instanceof RequestError ? error.code : "") {
    case "unauthorized":
      return "This device can no longer use this connection.";
    case "conflict":
      return "The connection just changed. Try again.";
    case "limited":
      return "Too many requests. Wait a moment and try again.";
    default:
      return "The message could not be checked. Try again.";
  }
}

/** Made-up IDs in each platform's own form; none of them is ever used. */
const SAMPLES = {
  discord: {
    id: "100000000000000002",
    thread: "100000000000000001",
    room: "100000000000000003",
    sender: "100000000000000004",
  },
  slack: {
    id: "1700000000.000200",
    thread: "1700000000.000100",
    room: "D00000000",
    sender: "U00000000",
  },
} as const;

/** Select values that no platform ID can be. */
const DIRECT = "direct";
const NOBODY = "nobody";

/** What the bot would do with a made-up message, asked of the engine. */
function Tester({
  config,
  provider,
  test,
}: {
  readonly config: ChannelConfig;
  readonly provider: keyof typeof SAMPLES;
  readonly test: ((message: Incoming) => Promise<Decision>) | undefined;
}) {
  const textId = useId();
  const { rooms, users, roles } = config;
  const [text, setText] = useState("");
  const [room, setRoom] = useState<string | null>(null);
  const [user, setUser] = useState<string | null>(null);
  const [role, setRole] = useState(NOBODY);
  const [thread, setThread] = useState(false);
  const [mentioned, setMentioned] = useState(true);
  const [replied, setReplied] = useState(false);
  const [other, setOther] = useState(false);
  const [busy, setBusy] = useState(false);
  /** The last answer, with all it depended on. */
  const [answer, setAnswer] = useState<{
    readonly asked: string;
    readonly text: string;
    readonly failed: boolean;
  } | null>(null);

  // A choice whose ID left the connection falls back to one still there.
  const place =
    room === DIRECT || (room !== null && rooms.includes(room))
      ? room
      : (rooms[0] ?? DIRECT);
  const sender =
    user === NOBODY || (user !== null && users.includes(user))
      ? user
      : (users[0] ?? NOBODY);
  const held = roles.includes(role) ? role : NOBODY;
  const dm = place === DIRECT;
  const sample = SAMPLES[provider];
  const message: Incoming = {
    id: sample.id,
    room: dm ? sample.room : place,
    thread: thread && !dm ? sample.thread : null,
    sender: sender === NOBODY ? sample.sender : sender,
    roles: held === NOBODY || dm ? [] : [held],
    text,
    dm,
    mentioned,
    replied,
    other_mention: other,
  };
  const asked = JSON.stringify([config, message]);
  const shown = !busy && answer?.asked === asked ? answer : null;

  const check = () => {
    if (test === undefined || busy) return;
    setBusy(true);
    test(message).then(
      (decision) => {
        setBusy(false);
        setAnswer({ asked, text: outcome(decision, message), failed: false });
      },
      (error: unknown) => {
        setBusy(false);
        setAnswer({ asked, text: testFailure(error), failed: true });
      },
    );
  };

  return (
    <>
      <div className="flex flex-col gap-1 px-3 py-2">
        <label
          htmlFor={textId}
          className="text-base font-medium text-foreground"
        >
          Message
        </label>
        <Textarea
          id={textId}
          value={text}
          rows={2}
          maxLength={2000}
          placeholder="What someone writes"
          onChange={(event) => {
            setText(event.target.value);
          }}
        />
      </div>
      <ChoiceRow
        label="Sent in"
        value={place}
        choices={[
          ...rooms.map((id) => [id, id] as const),
          [DIRECT, "Direct message"],
        ]}
        disabled={false}
        onChange={setRoom}
      />
      <ChoiceRow
        label="Sent by"
        value={sender}
        choices={[
          ...users.map((id) => [id, id] as const),
          [NOBODY, "Someone not listed"],
        ]}
        disabled={false}
        onChange={setUser}
      />
      {roles.length === 0 || dm ? null : (
        <ChoiceRow
          label="Their role"
          value={held}
          choices={[
            [NOBODY, "No listed role"],
            ...roles.map((id) => [id, id] as const),
          ]}
          disabled={false}
          onChange={setRole}
        />
      )}
      <div className="flex flex-wrap gap-x-5 px-3 py-1">
        <Checkbox
          label="Mentions the bot"
          checked={mentioned}
          onCheckedChange={setMentioned}
        />
        <Checkbox
          label="Replies to the bot"
          checked={replied}
          onCheckedChange={setReplied}
        />
        <Checkbox
          label="Mentions someone else"
          checked={other}
          onCheckedChange={setOther}
        />
        {dm ? null : (
          <Checkbox
            label="In a new thread"
            checked={thread}
            onCheckedChange={setThread}
          />
        )}
      </div>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2">
        <Button
          size="sm"
          variant="secondary"
          disabled={test === undefined}
          aria-busy={busy}
          onClick={check}
        >
          Check message
        </Button>
        {shown?.failed === true ? (
          <Problem>{shown.text}</Problem>
        ) : (
          <p
            role="status"
            className={cn(
              "min-w-0 flex-1 basis-1/2 text-sm",
              shown === null
                ? "text-muted-foreground"
                : "font-medium text-foreground",
            )}
          >
            {test === undefined
              ? "Available once the channel is on and saved."
              : busy
                ? "Checking…"
                : (shown?.text ?? "Nothing is sent or stored.")}
          </p>
        )}
      </div>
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
  const { provider, rooms, overrides } = config;
  if (provider !== "discord" && provider !== "slack") return null;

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
          provider={provider}
          base={room === ""}
          users={config.users.length}
          disabled={disabled}
          onChange={change}
        />
      )}
      <SettingsGroup>
        <Expander id="channel-tester" label="Try a message">
          <Tester config={config} provider={provider} test={test} />
        </Expander>
      </SettingsGroup>
    </SettingsSection>
  );
}
