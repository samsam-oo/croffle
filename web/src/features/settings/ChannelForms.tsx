import { Check, CircleQuestionMark, Copy, ExternalLink } from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import {
  Button,
  buttonVariants,
  Checkbox,
  cn,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  SettingsRow,
  SettingsSelect,
} from "../../ui";
import { Disclosure } from "../chat/Disclosure";
import type { Bot } from "../connection";
import { audienceText } from "./ChannelAccess";
import * as api from "./channels";
import { errorCode } from "./channelStore";
import { Expander } from "./Expander";
import { HttpNote } from "./HttpNote";
import { Field } from "./McpServerForm";
import { Problem } from "./Problem";

const EMPTY: api.Secrets = { token: "", app_token: "" };

/** A new signing secret: 32 random bytes as hex. */
function signingSecret(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(32)), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
}

/** Empty credentials, but for a hook, whose secret starts out made up here. */
export function blankSecrets(provider: api.Provider): api.Secrets {
  return provider === "incoming" ? { ...EMPTY, token: signingSecret() } : EMPTY;
}

/** Why the engine or the platform refused credentials. */
function secretsFailure(
  provider: api.Provider,
  error: unknown,
  replacing: boolean,
): string {
  const name = api.PROVIDERS[provider];
  switch (errorCode(error)) {
    case "invalid":
      switch (provider) {
        case "outgoing":
          return "The engine refused this. The address must be a public https:// address.";
        case "incoming":
          return "The engine refused this signing secret.";
        default:
          return `${name} refused this. Copy ${provider === "slack" ? "both tokens" : "the token"} again.`;
      }
    case "conflict":
      if (replacing) {
        return api.isChat(provider)
          ? "This token belongs to another bot, or something changed first. Add another bot as a new channel."
          : "Something changed first. Try again.";
      }
      return api.isChat(provider)
        ? "This bot is already connected, or another channel has this name."
        : "Another webhook has this name.";
    case "forbidden":
      return provider === "slack"
        ? "Slack refused the app-level token. It needs the scope connections:write."
        : "The engine refused this request.";
    case "limited":
      return `The engine stores up to ${String(api.MAX_CONNECTIONS)} channels, or there were too many requests. Try again later.`;
    case "unauthorized":
      return "This device can no longer change channels.";
    default:
      return api.isChat(provider)
        ? `${name} or the engine could not be reached. Try again.`
        : "The engine could not be reached. Try again.";
  }
}

/**
 * Copies `value` where the browser allows it, and says so; otherwise there is
 * no button. `onSelect` selects the text when the browser refuses.
 */
function CopyButton({
  label,
  value,
  onSelect,
}: {
  readonly label: string;
  readonly value: string;
  readonly onSelect: () => void;
}) {
  const [notice, setNotice] = useState<string | null>(null);
  if (!window.isSecureContext || !("clipboard" in navigator)) return null;
  return (
    <span className="flex shrink-0 flex-wrap items-center gap-2">
      <Button
        variant="secondary"
        size="sm"
        aria-label={label}
        onClick={() => {
          navigator.clipboard.writeText(value).then(
            () => {
              setNotice("Copied.");
            },
            () => {
              onSelect();
              setNotice("Could not copy. The text is selected.");
            },
          );
        }}
      >
        <Copy aria-hidden="true" className="size-4" />
        Copy
      </Button>
      <span role="status" className="text-xs text-muted-foreground">
        {notice}
      </span>
    </span>
  );
}

/** Text to use elsewhere, with a copy button where the browser allows one. */
export function CopyText({
  label,
  value,
}: {
  readonly label: string;
  readonly value: string;
}) {
  const code = useRef<HTMLElement>(null);
  const select = () => {
    if (code.current !== null) {
      window.getSelection()?.selectAllChildren(code.current);
    }
  };
  return (
    <div className="flex min-w-0 flex-col items-start gap-2">
      <code
        ref={code}
        aria-label={label}
        onClick={select}
        className="
          w-full rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
          break-all text-foreground select-all
        "
      >
        {value}
      </code>
      <CopyButton
        label={`Copy ${label.toLowerCase()}`}
        value={value}
        onSelect={select}
      />
    </div>
  );
}

function PlatformLink({
  href,
  children,
}: {
  readonly href: string;
  readonly children: string;
}) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      referrerPolicy="no-referrer"
      className={cn(
        buttonVariants({ variant: "outline", size: "sm" }),
        "self-start",
      )}
    >
      <ExternalLink aria-hidden="true" className="size-4" />
      {children}
    </a>
  );
}

/**
 * How to get what the form asks for, at the platform or the other service;
 * closed until it is wanted.
 */
function Guide({ provider }: { readonly provider: api.Provider }) {
  let link: ReactNode = null;
  let steps: readonly string[];
  switch (provider) {
    case "discord":
      link = (
        <PlatformLink href="https://discord.com/developers/applications">
          Discord Developer Portal
        </PlatformLink>
      );
      steps = [
        "Create an application and open its Bot page.",
        "Turn on Message Content Intent, then reset and copy the token.",
        "Invite the bot with View Channels, Send Messages, Read Message History, and Add Reactions. File uploads also need Attach Files; channel and attachment reads need View Channels. For threads, add Create Public Threads and Send Messages in Threads; without them, it cannot answer there.",
        "To keep others from adding the bot to their servers, set Install Link to None under Installation, then turn off Public Bot.",
      ];
      break;
    case "slack":
      link = (
        <PlatformLink href="https://api.slack.com/apps">
          Slack app settings
        </PlatformLink>
      );
      steps = [
        "Create an app and turn on Socket Mode. Its app-level token needs connections:write.",
        "Add the bot scopes chat:write, reactions:write, app_mentions:read, channels:history, groups:history (private channels), and im:history (direct messages). File uploads need files:write; reading attachments needs files:read. Fine-grained permissions cannot add scopes the installed bot token does not have.",
        "Subscribe to the bot events app_mention, message.channels, message.groups, and message.im.",
        "For direct messages, turn on the Messages Tab under App Home and let people send messages from it.",
        "Optional, for Slack’s stop button in threads: make the app an agent in Slack’s app settings and subscribe to the bot event agent_session_stopped. The bot answers without this, and croffle does not turn it on for you. Warning: an existing app that switches from assistant_view to agent_view cannot switch back.",
        "Install the app, copy the bot token, and invite the bot to each channel.",
      ];
      break;
    case "incoming":
      steps = [
        "Copy the signing secret into the service that sends the events.",
        "After you add the webhook, its page shows the address to send to.",
        "The sender signs each JSON body with X-Hub-Signature-256, as GitHub does, and must be able to reach this engine.",
      ];
      break;
    case "outgoing":
      steps = [
        "Create a webhook in the service that should receive data and copy its https:// address.",
        "Bots you allow can post JSON to this one address and never see it.",
      ];
  }
  const title = api.isChat(provider)
    ? `How to connect ${api.PROVIDERS[provider]}`
    : "How to connect";
  return (
    <Disclosure
      icon={
        <CircleQuestionMark aria-hidden="true" className="size-4 shrink-0" />
      }
      summary={<span className="font-medium text-foreground">{title}</span>}
      title={title}
    >
      <ol className="flex list-decimal flex-col gap-1 pl-5 text-sm">
        {steps.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ol>
      {link}
    </Disclosure>
  );
}

const GRANTS = [
  { field: "send", label: "Send" },
  { field: "react", label: "React" },
  { field: "history", label: "Read history" },
] as const;

/** What “Read history” allows. */
export function historyGrantHelp(provider: "discord" | "slack"): string {
  return `Only the answering bot can search messages the engine kept automatically; it needs no grant. Read history looks up older messages still visible on ${api.PROVIDERS[provider]}, even from before it was connected, and sends them to the bot’s AI provider. Never direct messages.`;
}

/** What one bot may do by itself; a webhook can only be sent to. */
export function GrantBoxes({
  provider,
  grant,
  disabled = false,
  onChange,
}: {
  readonly provider: api.Provider;
  readonly grant: api.Grant;
  readonly disabled?: boolean;
  readonly onChange: (grant: api.Grant) => void;
}) {
  return (api.isChat(provider) ? GRANTS : GRANTS.slice(0, 1)).map(
    ({ field, label }) => (
      <Checkbox
        key={field}
        label={label}
        checked={grant[field]}
        disabled={disabled}
        onCheckedChange={(checked) => {
          onChange({ ...grant, [field]: checked });
        }}
      />
    ),
  );
}

/**
 * Which bot or connection the permissions below are for. One alone is only
 * named.
 */
export function ScopeRow({
  label,
  value,
  options,
  answers,
  saving = false,
  onChange,
}: {
  readonly label: string;
  readonly value: string | number;
  readonly options: readonly {
    readonly value: string | number;
    readonly label: string;
  }[];
  /** Whether the bot shown is the one that answers on the connection. */
  readonly answers: boolean;
  readonly saving?: boolean;
  readonly onChange: (value: string) => void;
}) {
  const [only] = options;
  return (
    <SettingsRow
      label={label}
      description={
        // On one line, so a save never moves the controls below.
        <span className="flex flex-wrap gap-x-2">
          <span>{answers ? "Answers here" : "Another bot answers here"}</span>
          <span role="status">{saving ? "Saving…" : ""}</span>
        </span>
      }
      control={
        only !== undefined && options.length === 1 ? (
          <span className="min-w-0 text-base wrap-break-word">
            {only.label}
          </span>
        ) : (
          <SettingsSelect
            aria-label={label}
            value={value}
            options={options}
            onValueChange={onChange}
          />
        )
      }
    />
  );
}

export const TOKEN_LABELS: Readonly<Record<api.Provider, string>> = {
  discord: "Bot token",
  slack: "Bot token",
  incoming: "Signing secret",
  outgoing: "Webhook address",
};

/**
 * The credentials a provider takes, under a note when the page is on plain
 * HTTP; only a new signing secret is shown. A problem moves the focus to its
 * field.
 */
export function SecretFields({
  provider,
  value,
  problem,
  busy,
  onChange,
}: {
  readonly provider: api.Provider;
  readonly value: api.Secrets;
  readonly problem: api.SecretsProblem | null;
  readonly busy: boolean;
  readonly onChange: (value: api.Secrets) => void;
}) {
  const hook = provider === "incoming";
  const token = useRef<HTMLInputElement>(null);
  const appToken = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (problem === null) return;
    (problem.field === "token" ? token : appToken).current?.focus();
  }, [problem]);
  const shared = {
    autoComplete: "off",
    autoCapitalize: "none",
    autoCorrect: "off",
    spellCheck: false,
    readOnly: busy,
  } as const;
  return (
    <>
      <HttpNote />
      <Field
        {...shared}
        ref={token}
        label={TOKEN_LABELS[provider]}
        help={
          hook
            ? "Copy it now: it is not shown again. You can also enter your own."
            : "Encrypted on your engine and never shown again."
        }
        problem={problem?.field === "token" ? problem.text : null}
        type={hook ? "text" : "password"}
        placeholder={
          provider === "slack"
            ? "xoxb-…"
            : provider === "outgoing"
              ? "https://…"
              : undefined
        }
        value={value.token}
        onChange={(event) => {
          onChange({ ...value, token: event.target.value.trim() });
        }}
      />
      {hook && value.token !== "" ? (
        <CopyButton
          // A new secret has not been copied yet.
          key={value.token}
          label="Copy signing secret"
          value={value.token}
          onSelect={() => {
            token.current?.select();
          }}
        />
      ) : null}
      {provider === "slack" ? (
        <Field
          {...shared}
          ref={appToken}
          label="App-level token"
          problem={problem?.field === "app_token" ? problem.text : null}
          type="password"
          placeholder="xapp-…"
          value={value.app_token}
          onChange={(event) => {
            onChange({ ...value, app_token: event.target.value.trim() });
          }}
        />
      ) : null}
    </>
  );
}

/** Replaces a connection's credentials with others of the same bot. */
export function ReplaceSecrets({
  provider,
  onReplace,
  onClose,
}: {
  readonly provider: api.Provider;
  readonly onReplace: (secrets: api.Secrets) => Promise<void>;
  /** Called with whether they were replaced. */
  readonly onClose: (replaced: boolean) => void;
}) {
  const [secrets, setSecrets] = useState(() => blankSecrets(provider));
  const [problem, setProblem] = useState<api.SecretsProblem | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const found = api.secretsProblem(provider, secrets);
    setProblem(found);
    if (found !== null) return;
    setBusy(true);
    setFailure(null);
    onReplace(secrets).then(
      () => {
        onClose(true);
      },
      (error: unknown) => {
        setBusy(false);
        setFailure(
          `${secretsFailure(provider, error, true)} The old credentials stay in use.`,
        );
      },
    );
  };

  return (
    <form
      noValidate
      aria-label="Replace credentials"
      aria-busy={busy}
      onSubmit={submit}
      className="flex flex-col gap-3 px-3 py-2"
    >
      <SecretFields
        provider={provider}
        value={secrets}
        problem={problem}
        busy={busy}
        onChange={(next) => {
          setSecrets(next);
          setProblem(null);
        }}
      />
      <Problem>{failure}</Problem>
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={busy}>
          {busy ? "Checking…" : "Replace"}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          disabled={busy}
          onClick={() => {
            onClose(false);
          }}
        >
          Cancel
        </Button>
      </div>
    </form>
  );
}

export const KINDS: readonly api.Provider[] = [
  "discord",
  "slack",
  "incoming",
  "outgoing",
];

const SUMMARY: Readonly<Record<api.Provider, string>> = {
  discord: "People talk to one of your bots on Discord.",
  slack: "People talk to one of your bots in Slack.",
  incoming:
    "Another service sends events, and a bot works on each one. Results are not shown in chat or posted back.",
  outgoing: "Bots you allow send data to another service.",
};

/** What a new Discord or Slack bot is open to, and what it answers. */
interface Access {
  readonly all_rooms: boolean;
  readonly all_users: boolean;
  readonly mention: boolean;
  readonly dm: boolean;
}

const OPEN: Access = {
  all_rooms: true,
  all_users: true,
  mention: true,
  dm: true,
};

const ACCESS = [
  {
    title: "Open to",
    choices: [
      { field: "all_rooms", label: "All channels" },
      { field: "all_users", label: "Everyone" },
    ],
  },
  {
    title: "Answers",
    choices: [
      { field: "mention", label: "Mentions and replies" },
      { field: "dm", label: "Direct messages" },
    ],
  },
] as const;

/** What the unchecked boxes leave to do on the page of the channel. */
function leftToDo(access: Access): string | null {
  if (!access.mention && !access.dm) {
    return "Nothing starts an answer yet. You can set that up next.";
  }
  if (!access.all_users) {
    return access.all_rooms
      ? "You add the people next."
      : "You add the people and channels next.";
  }
  if (access.all_rooms) return null;
  return access.dm
    ? "Only direct messages until you add channels under Access."
    : "You add the channels next.";
}

/** Who can use a new platform bot, and what it answers, as four boxes. */
function AccessBoxes({
  provider,
  owner,
  value,
  disabled,
  onChange,
}: {
  readonly provider: "discord" | "slack";
  /** The answering bot in words. */
  readonly owner: string;
  readonly value: Access;
  readonly disabled: boolean;
  readonly onChange: (value: Access) => void;
}) {
  const audience = audienceText(provider, value, owner);
  const left = leftToDo(value);
  return (
    <div className="flex flex-col gap-2 rounded-xl bg-surface px-3 py-2">
      <div className="grid grid-cols-2 gap-x-3">
        {ACCESS.map(({ title, choices }) => (
          <div
            key={title}
            role="group"
            aria-label={title}
            className="flex min-w-0 flex-col items-start"
          >
            <span className="text-sm font-medium text-foreground">{title}</span>
            {choices.map(({ field, label }) => (
              <Checkbox
                key={field}
                label={label}
                checked={value[field]}
                disabled={disabled}
                onCheckedChange={(checked) => {
                  onChange({ ...value, [field]: checked });
                }}
              />
            ))}
          </div>
        ))}
      </div>
      {left === null ? null : (
        <p role="status" className="text-xs text-foreground">
          {left}
        </p>
      )}
      {audience === null ? null : (
        <p className="text-xs text-muted-foreground">{audience}</p>
      )}
    </div>
  );
}

/** Whether answers of a new platform bot may look up older messages. */
function HistoryBox({
  provider,
  checked,
  disabled,
  onChange,
}: {
  readonly provider: "discord" | "slack";
  readonly checked: boolean;
  readonly disabled: boolean;
  readonly onChange: (checked: boolean) => void;
}) {
  const helpId = useId();
  return (
    <div className="flex flex-col items-start rounded-xl bg-surface px-3 py-2">
      <Checkbox
        label="Read platform history"
        aria-describedby={helpId}
        checked={checked}
        disabled={disabled}
        onCheckedChange={onChange}
      />
      <p id={helpId} className="text-xs text-muted-foreground">
        {`When a person asks, the bot can read older messages of that conversation, even from before you connected ${api.PROVIDERS[provider]}. They are sent to its AI provider. For chats and schedules, “Read history” under “On its own” is a separate choice.`}
      </p>
    </div>
  );
}

/**
 * What the chosen bot may do by itself at first: look up older messages on a
 * platform, or send, which is all an outgoing webhook is for.
 */
function firstGrant(provider: api.Provider): api.Grant {
  return {
    ...api.noGrant(0),
    send: provider === "outgoing",
    history: api.isChat(provider),
  };
}

interface AddChannelProps {
  /** The kind the address names, also after Back. */
  readonly provider: api.Provider;
  readonly onProvider: (provider: api.Provider) => void;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  /** The bot the chat shows, chosen first. */
  readonly botId: number | undefined;
  readonly connections: readonly api.Connection[];
  /** Must stay the same function between renders. */
  readonly onBusy: (busy: boolean) => void;
  /** Answers the ID of the new channel, or null when it is already gone. */
  readonly onAdd: (
    config: api.ChannelConfig,
    secrets: api.Secrets,
  ) => Promise<string | null>;
  /** Called with that ID, unless the form that sent it was left meanwhile. */
  readonly onAdded: (id: string | null) => void;
}

/**
 * The panel of the "Add channel" dialog; its parent owns the `Dialog`. Keys
 * stop here, so the Settings window's shortcuts never act under it.
 */
export function AddChannel(props: AddChannelProps) {
  return (
    <DialogContent
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
      className="mcp-dialog-width gap-4 overflow-clip p-4"
    >
      <DialogHeader className="gap-0.5">
        <DialogTitle>Add channel</DialogTitle>
        <DialogDescription>
          Connect a chat bot or a webhook to one of your bots.
        </DialogDescription>
      </DialogHeader>
      <AddChannelForm {...props} />
    </DialogContent>
  );
}

function AddChannelForm({
  provider,
  onProvider,
  bots,
  labels,
  botId,
  connections,
  onBusy,
  onAdd,
  onAdded,
}: AddChannelProps) {
  const ownerId = useId();
  const kindId = useId();
  const grantId = useId();
  const nameField = useRef<HTMLInputElement>(null);
  /** The request this form waits for; null again once its kind is left. */
  const request = useRef<object | null>(null);
  const [name, setName] = useState("");
  const suggested = bots.find((bot) => bot.id === botId);
  const [owner, setOwner] = useState((suggested ?? bots[0])?.id);
  // After a reload, the bot the chat shows may be known only later.
  const [settled, setSettled] = useState(suggested !== undefined);
  if (!settled && suggested !== undefined) {
    setSettled(true);
    setOwner(suggested.id);
  }
  const [access, setAccess] = useState(OPEN);
  const [platformHistory, setPlatformHistory] = useState(true);
  const [appTools, setAppTools] = useState<boolean>(
    api.OPEN_ANSWER_DEFAULTS.app_tools,
  );
  const [memory, setMemory] = useState<boolean>(
    api.OPEN_ANSWER_DEFAULTS.memory,
  );
  const [userProfile, setUserProfile] = useState<boolean>(
    api.OPEN_ANSWER_DEFAULTS.user_profile,
  );
  const [grant, setGrant] = useState(() => firstGrant(provider));
  const [secrets, setSecrets] = useState(() => blankSecrets(provider));
  const [nameProblem, setNameProblem] = useState<string | null>(null);
  const [problem, setProblem] = useState<api.SecretsProblem | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [seen, setSeen] = useState(provider);
  if (seen !== provider) {
    // A credential typed for one platform never goes to another.
    setSeen(provider);
    setSecrets(blankSecrets(provider));
    setPlatformHistory(true);
    setAppTools(api.OPEN_ANSWER_DEFAULTS.app_tools);
    setMemory(api.OPEN_ANSWER_DEFAULTS.memory);
    setUserProfile(api.OPEN_ANSWER_DEFAULTS.user_profile);
    setGrant(firstGrant(provider));
    setProblem(null);
    setNameProblem(null);
    setFailure(null);
    setBusy(false);
  }
  useEffect(
    () => () => {
      request.current = null;
      onBusy(false);
    },
    [provider, onBusy],
  );
  // The chosen bot may be deleted on another device meanwhile.
  const chosen = bots.find((bot) => bot.id === owner);
  const chat = api.isChat(provider) ? provider : null;
  const chosenName =
    chosen === undefined ? "the bot" : (labels.get(chosen.id) ?? chosen.name);

  const granted = GRANTS.filter(({ field }) => grant[field]).map(
    ({ label }) => label,
  );

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || chosen === undefined) return;
    const trimmed = name.trim();
    const nameText =
      api.nameProblem(trimmed) ??
      (api.nameTaken(connections, provider, trimmed, null)
        ? "Another channel already has this name."
        : null);
    const found = api.secretsProblem(provider, secrets);
    setNameProblem(nameText);
    // One at a time, from the top: each takes the focus.
    setProblem(nameText === null ? found : null);
    if (nameText !== null) {
      nameField.current?.focus();
      return;
    }
    if (found !== null) return;
    const sent = {};
    request.current = sent;
    setBusy(true);
    onBusy(true);
    setFailure(null);
    const config = api.newConfig(provider, trimmed, chosen.id);
    const { all_rooms, all_users, mention, dm } = access;
    onAdd(
      {
        ...config,
        ...(chat === null
          ? {}
          : {
              all_rooms,
              all_users,
              rules: {
                ...config.rules,
                mention,
                replied: mention,
                dm,
                platform_history: platformHistory,
                app_tools: appTools,
                memory,
                user_profile: userProfile,
              },
            }),
        grants: api.grantsAny(grant) ? [{ ...grant, bot: chosen.id }] : [],
      },
      secrets,
    ).then(
      (added) => {
        if (request.current === sent) onAdded(added);
      },
      (error: unknown) => {
        if (request.current !== sent) return;
        setFailure(secretsFailure(provider, error, false));
        setBusy(false);
        onBusy(false);
      },
    );
  };

  return (
    <form
      noValidate
      aria-busy={busy}
      onSubmit={submit}
      className="flex flex-col gap-4"
    >
      <div className="flex flex-col gap-2">
        <div
          role="group"
          aria-label="Kind"
          aria-describedby={kindId}
          className="grid grid-cols-2 gap-2"
        >
          {KINDS.map((kind) => {
            const pressed = kind === provider;
            return (
              <Button
                key={kind}
                variant="ghost"
                aria-pressed={pressed}
                disabled={busy}
                onClick={() => {
                  if (!pressed) onProvider(kind);
                }}
                className="
                  min-w-0 justify-start rounded-xl bg-surface px-3 py-2
                  text-left whitespace-normal
                  aria-pressed:bg-selected aria-pressed:text-foreground
                  aria-pressed:hover:bg-selected
                  aria-pressed:hover:text-foreground
                  aria-pressed:active:bg-selected
                "
              >
                <span className="min-w-0 flex-1">{api.PROVIDERS[kind]}</span>
                {pressed ? (
                  <Check aria-hidden="true" className="size-4 shrink-0" />
                ) : null}
              </Button>
            );
          })}
        </div>
        <p id={kindId} className="text-sm text-muted-foreground">
          {SUMMARY[provider]}
        </p>
      </div>
      <Field
        ref={nameField}
        label="Name"
        problem={nameProblem}
        placeholder="Team server"
        value={name}
        autoComplete="off"
        readOnly={busy}
        onChange={(event) => {
          setName(event.target.value);
          setNameProblem(null);
        }}
      />
      <div className="flex flex-col items-start gap-1">
        <label
          htmlFor={ownerId}
          className="text-sm font-medium text-foreground"
        >
          {provider === "outgoing" ? "Belongs to" : "Answering bot"}
        </label>
        <SettingsSelect
          id={ownerId}
          value={chosen?.id ?? ""}
          options={[
            ...(chosen === undefined
              ? [{ value: "", label: "Choose a bot", disabled: true }]
              : []),
            ...bots.map((bot) => ({
              value: bot.id,
              label: labels.get(bot.id) ?? bot.name,
            })),
          ]}
          disabled={busy}
          onValueChange={(value) => {
            setSettled(true);
            setOwner(Number(value));
          }}
        />
        {provider === "outgoing" ? (
          <p className="text-xs text-muted-foreground">
            This can’t be changed later.
          </p>
        ) : null}
      </div>
      <Guide key={provider} provider={provider} />
      <SecretFields
        // What the last kind's fields held is gone with them.
        key={`${provider} secrets`}
        provider={provider}
        value={secrets}
        problem={problem}
        busy={busy}
        onChange={(next) => {
          setSecrets(next);
          setProblem(null);
        }}
      />
      {chat === null ? null : (
        <>
          <aside
            aria-label="Memory and profile privacy"
            className="
              rounded-xl border border-warning/40 bg-warning/10 px-3 py-2
              text-sm text-foreground
            "
          >
            Answers to anyone allowed to use this bot can use its memory and
            your profile, which may reveal private details. The bot judges from
            the conversation who is speaking.{" "}
            {chat === "discord"
              ? "While memory is on, it also takes notes from conversations, as set under Automatic learning for the bot. "
              : null}
            Turn either off below to opt out.
          </aside>
          <aside
            aria-label="App tools privacy"
            className="
              rounded-xl border border-warning/40 bg-warning/10 px-3 py-2
              text-sm text-foreground
            "
          >
            By default, anyone allowed to use this bot can see your screen and
            files, control your computer, and run commands, subject to the bot’s
            existing tool permissions and approvals. Turn app tools off below to
            opt out.
          </aside>
          <div
            className="
              flex flex-col items-start rounded-xl bg-surface px-3 py-2
            "
          >
            <Checkbox
              label="Use app tools"
              checked={appTools}
              disabled={busy}
              onCheckedChange={setAppTools}
            />
            <Checkbox
              label="Use memory"
              checked={memory}
              disabled={busy}
              onCheckedChange={setMemory}
            />
            <Checkbox
              label="Use your profile"
              checked={userProfile}
              disabled={busy}
              onCheckedChange={setUserProfile}
            />
          </div>
          <AccessBoxes
            provider={chat}
            owner={chosenName}
            value={access}
            disabled={busy}
            onChange={setAccess}
          />
          <HistoryBox
            provider={chat}
            checked={platformHistory}
            disabled={busy}
            onChange={setPlatformHistory}
          />
        </>
      )}
      {provider === "incoming" ? null : (
        <div className="flex flex-col rounded-xl bg-surface">
          <Expander
            // Sending is all an outgoing webhook is for: shown at once.
            key={provider}
            label="On its own"
            value={granted.length === 0 ? "Nothing" : granted.join(", ")}
            needed={provider === "outgoing"}
          >
            <div
              role="group"
              aria-label={`What ${chosenName} can do on its own`}
              aria-describedby={grantId}
              className="flex flex-col gap-1 px-3 py-1"
            >
              <p id={grantId} className="text-xs text-muted-foreground">
                {chat === null
                  ? "When a chat or a schedule asks for it."
                  : access.all_rooms
                    ? "When a chat or a schedule asks for it, in every channel. Answering people needs no permission here."
                    : "When a chat or a schedule asks for it. Answering people needs no permission here."}
                {chat === null ? null : ` ${historyGrantHelp(chat)}`}
              </p>
              <div className="flex flex-wrap gap-x-6">
                <GrantBoxes
                  provider={provider}
                  grant={grant}
                  disabled={busy}
                  onChange={setGrant}
                />
              </div>
            </div>
          </Expander>
        </div>
      )}
      {/* Stays in reach at the bottom while a long form scrolls. It stops at
          the overlay's bottom padding, so its fill goes on below it, over
          the form there; the dialog clips that at its own end. */}
      <div
        className="
          sticky bottom-0 z-sticky -mx-4 -mb-4 flex flex-col gap-2
          bg-surface-raised px-4 py-3
          after:absolute after:inset-x-0 after:-bottom-10 after:h-10
          after:bg-surface-raised
        "
      >
        <Problem>{failure}</Problem>
        <DialogFooter className="flex-row justify-end">
          <DialogClose asChild>
            <Button variant="secondary" disabled={busy}>
              Cancel
            </Button>
          </DialogClose>
          <Button type="submit" disabled={busy || chosen === undefined}>
            {busy ? "Checking…" : "Add channel"}
          </Button>
        </DialogFooter>
      </div>
    </form>
  );
}
