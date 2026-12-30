import { Check, CircleQuestionMark, Copy, ExternalLink } from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  buttonVariants,
  Checkbox,
  cn,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  SettingsRow,
  SettingsSelect,
} from "../../ui";
import { Disclosure } from "../chat/Disclosure";
import type { Bot } from "../connection";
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

const REFUSED: Readonly<Record<api.Provider, PlainKey>> = {
  discord: "channels.refused.discord",
  slack: "channels.refused.slack",
  incoming: "channels.refused.signing",
  outgoing: "channels.refused.address",
};

/** Why the engine or the platform refused credentials, from its error code. */
function secretsFailure(
  provider: api.Provider,
  code: string,
  replacing: boolean,
): string {
  switch (code) {
    case "invalid":
      return t(REFUSED[provider]);
    case "conflict":
      if (replacing) {
        return api.isChat(provider)
          ? t("channels.refused.otherBot")
          : t("channels.refused.conflict");
      }
      return api.isChat(provider)
        ? t("channels.refused.connected")
        : t("channels.refused.webhookName");
    case "forbidden":
      return provider === "slack"
        ? t("channels.refused.slackScope")
        : t("channels.refused.request");
    case "limited":
      return t("channels.refused.limited", { max: api.MAX_CONNECTIONS });
    case "unauthorized":
      return t("channels.refused.access");
    default:
      return api.isChat(provider)
        ? t("channels.refused.platformUnreachable", {
            provider: api.providerName(provider),
          })
        : t("channels.refused.unreachable");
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
  const [notice, setNotice] = useState<PlainKey | null>(null);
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
              setNotice("channels.copied");
            },
            () => {
              onSelect();
              setNotice("channels.copyFailed");
            },
          );
        }}
      >
        <Copy aria-hidden="true" className="size-4" />
        {t("channels.copy")}
      </Button>
      <span role="status" className="text-xs text-muted-foreground">
        {notice === null ? null : t(notice)}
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
        label={t("channels.copyOf", { label: label.toLowerCase() })}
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
  let steps: readonly PlainKey[];
  switch (provider) {
    case "discord":
      link = (
        <PlatformLink href="https://discord.com/developers/applications">
          {t("channels.guide.discord.link")}
        </PlatformLink>
      );
      steps = [
        "channels.guide.discord.create",
        "channels.guide.discord.token",
        "channels.guide.discord.invite",
        "channels.guide.discord.threads",
        "channels.guide.discord.private",
      ];
      break;
    case "slack":
      link = (
        <PlatformLink href="https://api.slack.com/apps">
          {t("channels.guide.slack.link")}
        </PlatformLink>
      );
      steps = [
        "channels.guide.slack.create",
        "channels.guide.slack.scopes",
        "channels.guide.slack.events",
        "channels.guide.slack.dm",
        "channels.guide.slack.install",
      ];
      break;
    case "incoming":
      steps = ["channels.guide.incoming.secret", "channels.guide.incoming.add"];
      break;
    case "outgoing":
      steps = ["channels.guide.outgoing.create"];
  }
  const title = api.isChat(provider)
    ? t("channels.guide.of", { provider: api.providerName(provider) })
    : t("channels.guide");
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
          <li key={step}>{t(step)}</li>
        ))}
      </ol>
      {link}
    </Disclosure>
  );
}

const GRANTS = [
  { field: "send", label: "channels.grant.send" },
  { field: "react", label: "channels.grant.react" },
  { field: "history", label: "channels.grant.history" },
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
        label={t(label)}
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
          <span>
            {answers
              ? t("channels.bots.answers")
              : t("channels.bots.otherAnswers")}
          </span>
          <span role="status">{saving ? t("channels.saving") : ""}</span>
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

const TOKEN_NAMES: Readonly<Record<api.Provider, PlainKey>> = {
  discord: "channels.secret.token",
  slack: "channels.secret.token",
  incoming: "channels.secret.signing",
  outgoing: "channels.secret.address",
};

/** What the `token` of a provider's credentials is. */
export function tokenName(provider: api.Provider): string {
  return t(TOKEN_NAMES[provider]);
}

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
        label={tokenName(provider)}
        help={hook ? t("channels.secret.signing.hint") : undefined}
        problem={problem?.field === "token" ? t(problem.reason) : null}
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
          label={t("channels.secret.signing.copy")}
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
          label={t("channels.secret.appToken")}
          problem={problem?.field === "app_token" ? t(problem.reason) : null}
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
  /** The error code of the last try. */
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
        setFailure(errorCode(error));
      },
    );
  };

  return (
    <form
      noValidate
      aria-label={t("channels.secret.replace.form")}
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
      <Problem>
        {failure === null ? null : secretsFailure(provider, failure, true)}
      </Problem>
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={busy}>
          {busy ? t("channels.checking") : t("channels.secret.replace")}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          disabled={busy}
          onClick={() => {
            onClose(false);
          }}
        >
          {t("channels.cancel")}
        </Button>
      </div>
    </form>
  );
}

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
    title: "channels.add.openTo",
    choices: [
      { field: "all_rooms", label: "channels.add.allRooms" },
      { field: "all_users", label: "channels.add.everyone" },
    ],
  },
  {
    title: "channels.add.answers",
    choices: [
      { field: "mention", label: "channels.add.mentions" },
      { field: "dm", label: "channels.add.dm" },
    ],
  },
] as const;

/** Who can use a new platform bot, and what it answers, as four boxes. */
function AccessBoxes({
  value,
  disabled,
  onChange,
}: {
  readonly value: Access;
  readonly disabled: boolean;
  readonly onChange: (value: Access) => void;
}) {
  return (
    <div className="grid grid-cols-2 gap-x-3 rounded-xl bg-surface px-3 py-2">
      {ACCESS.map(({ title, choices }) => (
        <div
          key={title}
          role="group"
          aria-label={t(title)}
          className="flex min-w-0 flex-col items-start"
        >
          <span className="text-sm font-medium text-foreground">
            {t(title)}
          </span>
          {choices.map(({ field, label }) => (
            <Checkbox
              key={field}
              label={t(label)}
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
  );
}

/**
 * What the chosen bot may do by itself at first: everything on a platform, or
 * send, which is all an outgoing webhook is for.
 */
function firstGrant(provider: api.Provider): api.Grant {
  const chat = api.isChat(provider);
  return { bot: 0, send: provider !== "incoming", react: chat, history: chat };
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
      aria-describedby={undefined}
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
      className="mcp-dialog-width gap-4 overflow-clip p-4"
    >
      <DialogHeader>
        <DialogTitle>{t("channels.add")}</DialogTitle>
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
  const [nameProblem, setNameProblem] = useState<PlainKey | null>(null);
  const [problem, setProblem] = useState<api.SecretsProblem | null>(null);
  /** The error code of the last try. */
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

  const granted = GRANTS.filter(({ field }) => grant[field]).map(({ label }) =>
    t(label),
  );

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || chosen === undefined) return;
    const trimmed = name.trim();
    const refused = api.connectionNameProblem(
      connections,
      provider,
      trimmed,
      null,
    );
    const found = api.secretsProblem(provider, secrets);
    setNameProblem(refused);
    // One at a time, from the top: each takes the focus.
    setProblem(refused === null ? found : null);
    if (refused !== null) {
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
        setFailure(errorCode(error));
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
      <div
        role="group"
        aria-label={t("channels.add.kind")}
        className="grid grid-cols-2 gap-2"
      >
        {api.KINDS.map((kind) => {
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
                min-w-0 justify-start rounded-xl bg-surface px-3 py-2 text-left
                whitespace-normal
                aria-pressed:bg-selected aria-pressed:text-foreground
                aria-pressed:hover:bg-selected
                aria-pressed:hover:text-foreground
                aria-pressed:active:bg-selected
              "
            >
              <span className="min-w-0 flex-1">{api.providerName(kind)}</span>
              {pressed ? (
                <Check aria-hidden="true" className="size-4 shrink-0" />
              ) : null}
            </Button>
          );
        })}
      </div>
      <Field
        ref={nameField}
        label={t("channels.name")}
        problem={nameProblem === null ? null : t(nameProblem)}
        placeholder={t("channels.add.name.example")}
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
          {provider === "outgoing"
            ? t("channels.belongsTo")
            : t("channels.answeringBot")}
        </label>
        <SettingsSelect
          id={ownerId}
          value={chosen?.id ?? ""}
          options={[
            ...(chosen === undefined
              ? [
                  {
                    value: "",
                    label: t("channels.add.chooseBot"),
                    disabled: true,
                  },
                ]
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
          <div
            className="
              flex flex-col items-start rounded-xl bg-surface px-3 py-2
            "
          >
            <Checkbox
              label={t("channels.add.appTools")}
              checked={appTools}
              disabled={busy}
              onCheckedChange={setAppTools}
            />
            <Checkbox
              label={t("channels.add.memory")}
              checked={memory}
              disabled={busy}
              onCheckedChange={setMemory}
            />
            <Checkbox
              label={t("channels.add.profile")}
              checked={userProfile}
              disabled={busy}
              onCheckedChange={setUserProfile}
            />
            <Checkbox
              label={t("channels.add.history")}
              checked={platformHistory}
              disabled={busy}
              onCheckedChange={setPlatformHistory}
            />
          </div>
          <AccessBoxes value={access} disabled={busy} onChange={setAccess} />
        </>
      )}
      {provider === "incoming" ? null : (
        <div className="flex flex-col rounded-xl bg-surface">
          <Expander
            // Sending is all an outgoing webhook is for: shown at once.
            key={provider}
            label={t("channels.add.own")}
            value={
              granted.length === 0
                ? t("channels.add.own.none")
                : granted.join(", ")
            }
            needed={provider === "outgoing"}
          >
            <div
              role="group"
              aria-label={
                chosen === undefined
                  ? t("channels.add.ownOf.unchosen")
                  : t("channels.add.ownOf", {
                      bot: labels.get(chosen.id) ?? chosen.name,
                    })
              }
              className="flex flex-wrap gap-x-6 px-3 py-1"
            >
              <GrantBoxes
                provider={provider}
                grant={grant}
                disabled={busy}
                onChange={setGrant}
              />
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
        <Problem>
          {failure === null ? null : secretsFailure(provider, failure, false)}
        </Problem>
        <DialogFooter className="flex-row justify-end">
          <DialogClose asChild>
            <Button variant="secondary" disabled={busy}>
              {t("channels.cancel")}
            </Button>
          </DialogClose>
          <Button type="submit" disabled={busy || chosen === undefined}>
            {busy ? t("channels.checking") : t("channels.add")}
          </Button>
        </DialogFooter>
      </div>
    </form>
  );
}
