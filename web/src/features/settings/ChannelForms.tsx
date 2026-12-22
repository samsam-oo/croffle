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
  SettingsSelect,
} from "../../ui";
import { Disclosure } from "../chat/Disclosure";
import type { Bot } from "../connection";
import { ChannelIcon } from "./ChannelIcon";
import * as api from "./channels";
import { errorCode } from "./channelStore";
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
function blank(provider: api.Provider): api.Secrets {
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
        "Invite the bot to your server with View Channels, Send Messages, Read Message History, and Add Reactions. For threads, add Create Public Threads and Send Messages in Threads.",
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
        "Add the bot scopes chat:write, reactions:write, app_mentions:read, and channels:history; groups:history for private channels and im:history for direct messages.",
        "Subscribe to the bot events app_mention and message.channels; message.groups and message.im as needed.",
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
  { field: "read", label: "Read recent" },
] as const;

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
function SecretFields({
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
  const [secrets, setSecrets] = useState(() => blank(provider));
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

const KINDS: readonly api.Provider[] = [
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

interface AddChannelProps {
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  /** The bot the chat shows, chosen first. */
  readonly botId: number | undefined;
  readonly connections: readonly api.Connection[];
  readonly onBusy: (busy: boolean) => void;
  readonly onAdd: (
    config: api.ChannelConfig,
    secrets: api.Secrets,
  ) => Promise<void>;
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
      className="mcp-dialog-width gap-4 p-4"
    >
      <DialogHeader className="gap-0.5">
        <DialogTitle>Add channel</DialogTitle>
        <DialogDescription>
          You choose who can use it in the next step.
        </DialogDescription>
      </DialogHeader>
      <AddChannelForm {...props} />
    </DialogContent>
  );
}

function AddChannelForm({
  bots,
  labels,
  botId,
  connections,
  onBusy,
  onAdd,
}: AddChannelProps) {
  const ownerId = useId();
  const kindId = useId();
  const grantId = useId();
  const nameField = useRef<HTMLInputElement>(null);
  const [provider, setProvider] = useState<api.Provider>("discord");
  const [name, setName] = useState("");
  const [owner, setOwner] = useState(
    () => (bots.find((bot) => bot.id === botId) ?? bots[0])?.id,
  );
  const [grant, setGrant] = useState(() => api.noGrant(0));
  const [secrets, setSecrets] = useState(EMPTY);
  const [nameProblem, setNameProblem] = useState<string | null>(null);
  const [problem, setProblem] = useState<api.SecretsProblem | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // The chosen bot may be deleted on another device meanwhile.
  const chosen = bots.find((bot) => bot.id === owner);
  const chosenName =
    chosen === undefined ? "the bot" : (labels.get(chosen.id) ?? chosen.name);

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
    setBusy(true);
    onBusy(true);
    setFailure(null);
    onAdd(
      {
        ...api.newConfig(provider, trimmed, chosen.id),
        grants:
          grant.send || grant.react || grant.read
            ? [{ ...grant, bot: chosen.id }]
            : [],
      },
      secrets,
    )
      .catch((error: unknown) => {
        setFailure(secretsFailure(provider, error, false));
      })
      .finally(() => {
        setBusy(false);
        onBusy(false);
      });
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
                  if (pressed) return;
                  // A credential typed for one platform never goes to another.
                  setProvider(kind);
                  setSecrets(blank(kind));
                  // Sending is all an outgoing webhook is for.
                  setGrant({ ...api.noGrant(0), send: kind === "outgoing" });
                  setProblem(null);
                  setNameProblem(null);
                  setFailure(null);
                }}
                className="
                  min-w-0 justify-start rounded-xl bg-surface p-2 text-left
                  whitespace-normal
                  aria-pressed:bg-selected aria-pressed:text-foreground
                  aria-pressed:hover:bg-selected
                  aria-pressed:hover:text-foreground
                  aria-pressed:active:bg-selected
                "
              >
                <ChannelIcon provider={kind} />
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
          value={chosen === undefined ? "" : String(chosen.id)}
          disabled={busy}
          onChange={(event) => {
            setOwner(Number(event.target.value));
          }}
        >
          {chosen === undefined ? (
            <option value="" disabled>
              Choose a bot
            </option>
          ) : null}
          {bots.map((bot) => (
            <option key={bot.id} value={bot.id}>
              {labels.get(bot.id) ?? bot.name}
            </option>
          ))}
        </SettingsSelect>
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
      {provider === "incoming" ? null : (
        <div
          role="group"
          aria-label={`What ${chosenName} can do on its own`}
          aria-describedby={grantId}
          className="flex flex-col gap-1 rounded-xl bg-surface px-3 py-2"
        >
          <span className="text-sm font-medium text-foreground">
            On its own
          </span>
          <p id={grantId} className="text-xs text-muted-foreground">
            {provider === "outgoing"
              ? "When a chat or a schedule asks for it."
              : "When a chat or a schedule asks for it. Answering people needs no permission here."}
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
      )}
      {/* Stays in reach at the bottom while a long form scrolls. */}
      <div
        className="
          sticky bottom-0 z-sticky -mx-4 -mb-4 flex flex-col gap-2 rounded-b-2xl
          bg-surface-raised px-4 py-3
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
