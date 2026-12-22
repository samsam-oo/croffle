import {
  ChevronLeft,
  CircleAlert,
  CircleQuestionMark,
  Plus,
  X,
} from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type SubmitEvent,
} from "react";

import {
  Badge,
  Button,
  Input,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  Switch,
  Textarea,
  type BadgeProps,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { Disclosure } from "../chat/Disclosure";
import { byteLength } from "../chat/text";
import type { Bot } from "../connection";
import {
  CopyText,
  GrantBoxes,
  ReplaceSecrets,
  TOKEN_LABELS,
} from "./ChannelForms";
import { ChannelIcon } from "./ChannelIcon";
import { ChannelRules } from "./ChannelRules";
import { ChannelPanel, ChannelTabs, tabId, type Tab } from "./ChannelTabs";
import * as api from "./channels";
import { errorCode, type Draft } from "./channelStore";
import { Confirm } from "./McpPage";
import { Field } from "./McpServerForm";
import { Problem } from "./Problem";

/** The search target of the Channels page, in its list and in a channel. */
export const CHANNELS_ID = "channels";

const RATES: readonly number[] = [5, 10, 20, 40, 60, api.MAX_RATE];

interface StatusText {
  readonly label: string;
  readonly variant: NonNullable<BadgeProps["variant"]>;
  /** What it means and what to do, when that is not plain. */
  readonly help: string | null;
}

/** A connection's state in words. */
export function statusText(
  { config, status }: api.Connection,
  shown: api.ChannelConfig = config,
): StatusText {
  if (!shown.enabled || !config.enabled) {
    return shown.enabled
      ? { label: "Starting", variant: "secondary", help: null }
      : { label: "Off", variant: "secondary", help: null };
  }
  const name = api.PROVIDERS[config.provider];
  switch (status) {
    case "connected":
      return {
        label: api.isChat(config.provider) ? "Connected" : "On",
        variant: "success",
        help: null,
      };
    case "connecting":
      return { label: "Connecting", variant: "secondary", help: null };
    case "disconnected":
      return {
        label: "Reconnecting",
        variant: "warning",
        help: `The connection to ${name} was lost. The engine keeps trying.`,
      };
    case "error":
      return {
        label: "Needs attention",
        variant: "destructive",
        help:
          config.provider === "discord"
            ? "Discord refused the connection. Check that Message Content Intent is on, or replace the token."
            : `${name} refused the connection. Check the app's settings there, or replace the credentials.`,
      };
    case "disabled":
      return {
        label: "Not running",
        variant: "warning",
        help: "If this stays, the device that set this channel up is no longer paired. Replace the credentials to run it from this device.",
      };
  }
}

function counted(count: number, one: string): string {
  return `${String(count)} ${one}${count === 1 ? "" : "s"}`;
}

/** What a channel is and does: its service, who answers what, and where. */
export function summaryText(config: api.ChannelConfig, owner: string): string {
  const { provider, rules, rooms } = config;
  const service = api.PROVIDERS[provider];
  if (provider === "incoming") {
    return `${service} · ${owner} works on each event`;
  }
  if (provider === "outgoing") {
    const senders = config.grants.filter(({ send }) => send).length;
    return `${service} · ${
      senders === 0
        ? "No bot can post yet"
        : `${counted(senders, "bot")} can post`
    }`;
  }
  if (config.users.length === 0 && config.roles.length === 0) {
    return `${service} · ${owner} · Open to no one yet`;
  }
  let mode = "Answers some messages";
  if (rules.receive_only) mode = "Does not answer";
  else if (rules.all) mode = "Answers everything";
  else if (rules.mention) mode = "Answers mentions";
  else if (rules.keywords.length > 0) mode = "Answers keywords";
  const where =
    rooms.length > 0
      ? counted(rooms.length, "channel")
      : rules.dm
        ? "direct messages"
        : "no channels yet";
  return `${service} · ${owner} · ${mode} · ${where}`;
}

/** Commits on Enter or when left; what the engine then holds is shown. */
function NameField({
  value,
  problemOf,
  onCommit,
}: {
  readonly value: string;
  readonly problemOf: (name: string) => string | null;
  readonly onCommit: (name: string) => void;
}) {
  const noteId = useId();
  const [seen, setSeen] = useState(value);
  const [text, setText] = useState(value);
  const [problem, setProblem] = useState<string | null>(null);
  if (seen !== value) {
    setSeen(value);
    setText(value);
    setProblem(null);
  }
  const commit = () => {
    const trimmed = text.trim();
    if (trimmed === value) {
      setText(value);
      setProblem(null);
      return;
    }
    const found = problemOf(trimmed);
    setProblem(found);
    if (found === null) onCommit(trimmed);
  };
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Input
        aria-label="Name"
        aria-invalid={problem !== null}
        aria-describedby={problem === null ? undefined : noteId}
        autoComplete="off"
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          setProblem(null);
        }}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit();
        }}
      />
      {problem === null ? null : (
        <p id={noteId} role="alert" className="text-xs text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/** The owner's directions for the bot; commits when left. */
function Instructions({
  value,
  placeholder,
  onCommit,
}: {
  readonly value: string;
  readonly placeholder: string;
  readonly onCommit: (text: string) => void;
}) {
  const [seen, setSeen] = useState(value);
  const [text, setText] = useState(value);
  if (seen !== value) {
    setSeen(value);
    setText(value);
  }
  const over = byteLength(text) > api.MAX_INSTRUCTIONS_BYTES;
  return (
    <div className="flex flex-col gap-1 px-3 py-2">
      <Textarea
        aria-label="Instructions"
        aria-invalid={over}
        rows={3}
        placeholder={placeholder}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
        }}
        onBlur={() => {
          if (!over && text !== value) onCommit(text);
        }}
      />
      {over ? (
        <p role="alert" className="text-xs text-destructive">
          Not saved: use at most 8 KB.
        </p>
      ) : null}
    </div>
  );
}

/** The words for one kind of ID on one platform. */
interface IdText {
  readonly title: string;
  readonly one: string;
  readonly placeholder: string;
  /** What an empty list means. */
  readonly empty: string;
}

/** One allowlist of platform IDs: remove any, or paste one or more to add. */
function IdList({
  provider,
  kind,
  text,
  ids,
  onChange,
}: {
  readonly provider: "discord" | "slack";
  readonly kind: api.IdKind;
  readonly text: IdText;
  readonly ids: readonly string[];
  readonly onChange: (ids: readonly string[]) => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState<string | null>(null);

  const add = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const read = api.readIds(provider, kind, typed);
    const next = [...new Set([...ids, ...read.ids])];
    let found: string | null = null;
    if (read.bad !== null) {
      found = `“${read.bad}” is not a ${api.PROVIDERS[provider]} ${text.one} ID.`;
    } else if (read.ids.length === 0) {
      found = `Paste a ${text.one} ID.`;
    } else if (next.length === ids.length) {
      found = "Already in the list.";
    } else if (next.length > api.MAX_IDS) {
      found = `Up to ${String(api.MAX_IDS)} entries.`;
    }
    setProblem(found);
    field.current?.focus();
    if (found !== null) return;
    setTyped("");
    onChange(next);
  };

  return (
    <div
      role="group"
      aria-label={text.title}
      className="flex flex-col gap-2 px-3 py-2"
    >
      <form noValidate onSubmit={add} className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <Field
            ref={field}
            label={text.title}
            problem={problem}
            {...(ids.length === 0 ? { help: text.empty } : {})}
            placeholder={text.placeholder}
            value={typed}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            enterKeyHint="done"
            onChange={(event) => {
              setTyped(event.target.value);
              setProblem(null);
            }}
          />
        </div>
        <Button
          type="submit"
          variant="secondary"
          disabled={typed.trim() === ""}
          aria-label={`Add ${text.one}`}
          // Beside the field, under its label.
          className="mt-6"
        >
          <Plus aria-hidden="true" className="size-4" />
          Add
        </Button>
      </form>
      {ids.length === 0 ? null : (
        <ul aria-label={text.title} className="flex flex-wrap gap-1">
          {ids.map((id) => (
            <li
              key={id}
              className="
                flex max-w-full min-w-0 items-center rounded-full bg-secondary
                pl-3 text-secondary-foreground
              "
            >
              <span className="min-w-0 truncate font-mono text-sm">{id}</span>
              <Button
                variant="ghost"
                size="icon"
                aria-label={`Remove ${text.one} ${id}`}
                onClick={() => {
                  field.current?.focus();
                  onChange(ids.filter((other) => other !== id));
                }}
              >
                <X aria-hidden="true" className="size-4" />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

const ID_TEXTS: Readonly<
  Record<"discord" | "slack", Readonly<Record<api.IdKind, IdText>>>
> = {
  discord: {
    rooms: {
      title: "Channel IDs",
      one: "channel",
      placeholder: "Channel ID",
      empty: "Where the bot reads and writes.",
    },
    users: {
      title: "User IDs",
      one: "user",
      placeholder: "User ID",
      empty: "Who may talk to the bot.",
    },
    roles: {
      title: "Role IDs",
      one: "role",
      placeholder: "Role ID",
      empty: "Optional. Their members may, too, but not in direct messages.",
    },
  },
  slack: {
    rooms: {
      title: "Channel IDs",
      one: "channel",
      placeholder: "C0123456789",
      empty: "Where the bot reads and writes.",
    },
    users: {
      title: "Member IDs",
      one: "member",
      placeholder: "U0123456789",
      empty: "Who may talk to the bot.",
    },
    roles: { title: "", one: "", placeholder: "", empty: "" },
  },
};

const ID_HELP: Readonly<Record<"discord" | "slack", string>> = {
  discord:
    "Turn on Developer Mode in Discord's advanced settings, then right-click a channel, user, or role to copy its ID.",
  slack:
    "A channel's ID is at the bottom of its details, a member's in the ⋮ menu of their profile.",
};

/** What each bot may do on a connection by itself. */
function BotsTab(props: GrantsProps) {
  return (
    <SettingsSection
      title="What bots can do on their own"
      description={
        api.isChat(props.config.provider)
          ? "When a chat or a schedule asks for it. Answering people needs no permission here."
          : "When a chat or a schedule asks for it."
      }
    >
      <SettingsGroup>
        <Grants {...props} />
      </SettingsGroup>
    </SettingsSection>
  );
}

interface GrantsProps {
  readonly config: api.ChannelConfig;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly onChange: (grants: readonly api.Grant[]) => void;
}

function Grants({ config, bots, labels, onChange }: GrantsProps) {
  if (bots.length === 0) {
    return (
      <p className="px-3 py-2 text-sm text-muted-foreground">No bots yet.</p>
    );
  }
  return (
    <ul aria-label="Bot access" className="flex flex-col">
      {bots.map((bot) => {
        const label = labels.get(bot.id) ?? bot.name;
        const grant =
          config.grants.find((entry) => entry.bot === bot.id) ??
          api.noGrant(bot.id);
        return (
          <li key={bot.id}>
            <div
              role="group"
              aria-label={label}
              className="
                flex settings-row flex-wrap items-center gap-x-4 gap-y-1 px-3
                py-1
              "
            >
              <span className="flex min-w-0 flex-1 basis-1/2 items-center gap-3">
                <BotAvatar name={bot.name} />
                <span className="flex min-w-0 flex-col">
                  <span className="text-base font-medium wrap-break-word">
                    {label}
                  </span>
                  {bot.id === config.owner && config.provider !== "outgoing" ? (
                    <span className="text-sm text-muted-foreground">
                      Answers here
                    </span>
                  ) : null}
                </span>
              </span>
              <span className="flex flex-wrap gap-x-5">
                <GrantBoxes
                  provider={config.provider}
                  grant={grant}
                  onChange={(next) => {
                    // A grant of nothing, or to a deleted bot, is dropped.
                    onChange([
                      ...config.grants.filter(
                        (entry) =>
                          entry.bot !== bot.id &&
                          bots.some((other) => other.id === entry.bot),
                      ),
                      ...(next.send || next.react || next.read ? [next] : []),
                    ]);
                  }}
                />
              </span>
            </div>
          </li>
        );
      })}
    </ul>
  );
}

/** The question before a removal, and the removal itself. */
function RemoveChannel({
  name,
  provider,
  onRemove,
}: {
  readonly name: string;
  readonly provider: api.Provider;
  readonly onRemove: () => Promise<void>;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  return (
    <div
      data-settings-escape={asking ? "" : undefined}
      onKeyDown={(event) => {
        if (event.key === "Escape" && asking) {
          event.preventDefault();
          setAsking(false);
          button.current?.focus();
        }
      }}
      className="flex flex-col gap-2 px-3 py-2"
    >
      <div>
        <Button
          ref={button}
          variant="outline"
          size="sm"
          aria-expanded={asking}
          disabled={busy}
          onClick={() => {
            setFailure(null);
            setAsking(!asking);
          }}
        >
          Remove channel
        </Button>
      </div>
      {asking ? (
        <Confirm
          question={
            api.isChat(provider)
              ? `Remove ${name}? The bot leaves ${api.PROVIDERS[provider]} at once, and the engine forgets its token and rules.`
              : `Remove ${name}? It stops at once, and the engine forgets its ${provider === "incoming" ? "address and secret" : "address"}.`
          }
          confirm="Remove"
          keep="Keep"
          destructive
          busy={busy}
          onConfirm={() => {
            setBusy(true);
            onRemove().catch((error: unknown) => {
              setBusy(false);
              setAsking(false);
              setFailure(
                errorCode(error) === "conflict"
                  ? "Something changed first. Try again."
                  : "Could not remove the channel. Try again.",
              );
              button.current?.focus();
            });
          }}
          onKeep={() => {
            setAsking(false);
            button.current?.focus();
          }}
        />
      ) : null}
      <Problem>{failure}</Problem>
    </div>
  );
}

/** Who may talk to a platform bot, and in which channels. */
function AccessTab({
  provider,
  config,
  onEdit,
}: {
  readonly provider: "discord" | "slack";
  readonly config: api.ChannelConfig;
  readonly onEdit: (change: Partial<api.ChannelConfig>) => void;
}) {
  const texts = ID_TEXTS[provider];
  return (
    <SettingsSection
      title="Who and where"
      description="Everyone and everywhere else is ignored."
    >
      <SettingsGroup>
        <IdList
          provider={provider}
          kind="users"
          text={texts.users}
          ids={config.users}
          onChange={(users) => {
            onEdit({ users });
          }}
        />
        <IdList
          provider={provider}
          kind="rooms"
          text={texts.rooms}
          ids={config.rooms}
          onChange={(rooms) => {
            onEdit({
              rooms,
              // Only a listed channel may have rules of its own.
              overrides: Object.fromEntries(
                Object.entries(config.overrides).filter(([room]) =>
                  rooms.includes(room),
                ),
              ),
            });
          }}
        />
        {provider === "discord" ? (
          <IdList
            provider={provider}
            kind="roles"
            text={texts.roles}
            ids={config.roles}
            onChange={(roles) => {
              onEdit({ roles });
            }}
          />
        ) : null}
      </SettingsGroup>
      <Disclosure
        icon={
          <CircleQuestionMark aria-hidden="true" className="size-4 shrink-0" />
        }
        summary="Where to find IDs"
        title="Where to find IDs"
      >
        <p>{ID_HELP[provider]}</p>
      </Disclosure>
    </SettingsSection>
  );
}

/** Where a hook's sender posts its events, and how. */
function AddressSection({ id }: { readonly id: string }) {
  return (
    <SettingsSection title="Send events to">
      <SettingsGroup>
        <div className="px-3 py-2">
          <CopyText
            label="Webhook address"
            value={`${window.location.origin}/hooks/${id}`}
          />
        </div>
      </SettingsGroup>
      <Disclosure
        icon={
          <CircleQuestionMark aria-hidden="true" className="size-4 shrink-0" />
        }
        summary="How to send events"
        title="How to send events"
      >
        <ul className="flex list-disc flex-col gap-1 pl-5">
          <li>
            POST a JSON object, signed in X-Hub-Signature-256 as GitHub does.
          </li>
          <li>Give each event a new X-GitHub-Delivery or X-Delivery-Id.</li>
          <li>
            Senders must be on a private network, unless the engine’s operator
            lets services on the internet send here.
          </li>
        </ul>
      </Disclosure>
    </SettingsSection>
  );
}

/** What the bot is told besides the message or event. */
function InstructionsSection({
  hook,
  value,
  onCommit,
}: {
  readonly hook: boolean;
  readonly value: string;
  readonly onCommit: (instructions: string) => void;
}) {
  return (
    <SettingsSection
      title="Instructions"
      description={
        hook
          ? "What to do with each event. Results are not shown in chat or posted back."
          : "Answers use only these, recent messages, and the memory or profile you turn on above: no tools or other chats."
      }
    >
      <SettingsGroup>
        <Instructions
          value={value}
          placeholder={
            hook
              ? "Summarize each new issue and suggest who should take it."
              : "Help with questions about our product. Keep answers short."
          }
          onCommit={onCommit}
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

/**
 * The bot that answers, or works on a hook's events. Another one is asked
 * about first; the focus stays here, so the arrow keys can move on to it.
 */
function AnsweringBot({
  config,
  owner,
  bots,
  labels,
  onSwitch,
}: {
  readonly config: api.ChannelConfig;
  /** The current bot in words, also once it was removed. */
  readonly owner: string;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly onSwitch: (bot: number) => void;
}) {
  const select = useRef<HTMLSelectElement>(null);
  const [asked, setAsked] = useState<number | null>(null);
  // The bot asked about may be deleted, or chosen, on another device.
  const next =
    asked === config.owner ? undefined : bots.find(({ id }) => id === asked);
  const name = next === undefined ? "" : (labels.get(next.id) ?? next.name);
  const close = () => {
    setAsked(null);
    select.current?.focus();
  };
  // Escape answers "Keep" from the select and from the question alike.
  const escape = next === undefined ? undefined : "";
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape" && next !== undefined) {
      event.preventDefault();
      close();
    }
  };
  return (
    <>
      <SettingsRow
        label="Answering bot"
        control={
          <SettingsSelect
            ref={select}
            aria-label="Answering bot"
            data-settings-escape={escape}
            onKeyDown={onKeyDown}
            value={next?.id ?? config.owner}
            onChange={(event) => {
              setAsked(Number(event.target.value));
            }}
          >
            {bots.some(({ id }) => id === config.owner) ? null : (
              <option value={config.owner} disabled>
                {owner}
              </option>
            )}
            {bots.map((bot) => (
              <option key={bot.id} value={bot.id}>
                {labels.get(bot.id) ?? bot.name}
              </option>
            ))}
          </SettingsSelect>
        }
      />
      <div
        aria-live="polite"
        data-settings-escape={escape}
        onKeyDown={onKeyDown}
      >
        {next === undefined ? null : (
          <div className="px-3 py-2">
            <Confirm
              question={`Switch from ${owner} to ${name}? ${name} does not see ${
                api.isChat(config.provider)
                  ? "earlier conversations, messages still waiting get no answer, and memory and profile are turned off for all channels. What bots may do on their own stays the same."
                  : "earlier events, and events still waiting are dropped."
              }`}
              confirm="Switch bot"
              keep="Keep"
              destructive={false}
              busy={false}
              focusKeep={false}
              onConfirm={() => {
                onSwitch(next.id);
                close();
              }}
              onKeep={close}
            />
          </div>
        )}
      </div>
    </>
  );
}

/** A channel's name, bot, and limit, its credentials, and its removal. */
function SetupTab({
  connection,
  config,
  owner,
  bots,
  labels,
  problemOf,
  secretsBlocked,
  onEdit,
  onReplace,
  onReplaced,
  onRemove,
}: {
  readonly connection: api.Connection;
  readonly config: api.ChannelConfig;
  readonly owner: string;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  /** Why the channel cannot have a name, or null when it can. */
  readonly problemOf: (name: string) => string | null;
  readonly secretsBlocked: string | null;
  readonly onEdit: (change: Partial<api.ChannelConfig>) => void;
  readonly onReplace: (secrets: api.Secrets) => Promise<void>;
  /** Told whether new credentials are in use since the last try. */
  readonly onReplaced: (replaced: boolean) => void;
  readonly onRemove: () => Promise<void>;
}) {
  const [replacing, setReplacing] = useState(false);
  const [returned, setReturned] = useState(false);
  const { provider } = config;
  return (
    <>
      <SettingsSection title="Details">
        <SettingsGroup>
          <SettingsRow
            label="Name"
            control={
              <NameField
                value={config.name}
                problemOf={problemOf}
                onCommit={(name) => {
                  onEdit({ name });
                }}
              />
            }
          />
          {provider === "outgoing" ? (
            <SettingsRow
              label="Belongs to"
              control={<span className="text-base">{owner}</span>}
            />
          ) : (
            <AnsweringBot
              config={config}
              owner={owner}
              bots={bots}
              labels={labels}
              onSwitch={(bot) => {
                onEdit(api.withOwner(config, bot));
              }}
            />
          )}
          {provider === "outgoing" ? null : (
            <SettingsRow
              label="Limit"
              description={
                provider === "incoming"
                  ? "Events over it are refused."
                  : "Messages over it get no answer."
              }
              control={
                <SettingsSelect
                  aria-label="Limit"
                  value={config.rate}
                  onChange={(event) => {
                    onEdit({ rate: Number(event.target.value) });
                  }}
                >
                  {[...new Set([...RATES, config.rate])]
                    .sort((a, b) => a - b)
                    .map((rate) => (
                      <option key={rate} value={rate}>
                        {`${String(rate)} a minute`}
                      </option>
                    ))}
                </SettingsSelect>
              }
            />
          )}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection
        title="Credentials"
        description={secretsBlocked ?? undefined}
      >
        <SettingsGroup>
          {replacing ? (
            <ReplaceSecrets
              provider={provider}
              onReplace={onReplace}
              onClose={(replaced) => {
                setReplacing(false);
                setReturned(true);
                onReplaced(replaced);
              }}
            />
          ) : (
            <SettingsRow
              label={
                provider === "slack" ? "Bot tokens" : TOKEN_LABELS[provider]
              }
              description="Encrypted on your engine."
              control={
                <Button
                  // Closing the form gives the focus back to its button.
                  autoFocus={returned}
                  variant="secondary"
                  size="sm"
                  disabled={secretsBlocked !== null}
                  onClick={() => {
                    onReplaced(false);
                    setReplacing(true);
                  }}
                >
                  Replace
                </Button>
              }
            />
          )}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection>
        <SettingsGroup>
          <RemoveChannel
            name={connection.config.name}
            provider={provider}
            onRemove={onRemove}
          />
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}

type TabId = "answers" | "access" | "events" | "bots" | "setup";

const SETUP: Tab<TabId> = { id: "setup", label: "Setup" };
const CHAT_TABS: readonly Tab<TabId>[] = [
  { id: "answers", label: "Answers" },
  { id: "access", label: "Access" },
  { id: "bots", label: "Bots" },
  SETUP,
];
const TABS: Readonly<Record<api.Provider, readonly Tab<TabId>[]>> = {
  discord: CHAT_TABS,
  slack: CHAT_TABS,
  incoming: [{ id: "events", label: "Events" }, SETUP],
  outgoing: [{ id: "bots", label: "Bots" }, SETUP],
};

/** What still keeps a channel from doing anything, and the tab to fix it. */
function nextStep(config: api.ChannelConfig): {
  readonly text: string;
  readonly tab: TabId;
  readonly action: string;
} | null {
  if (config.provider === "outgoing") {
    return config.grants.some(({ send }) => send)
      ? null
      : {
          text: "No bot can post here yet.",
          tab: "bots",
          action: "Choose bots",
        };
  }
  if (!api.isChat(config.provider)) return null;
  if (config.users.length === 0 && config.roles.length === 0) {
    return {
      text: "No one can use this channel yet. Add who may talk to the bot.",
      tab: "access",
      action: "Add people",
    };
  }
  if (config.rooms.length === 0 && !config.rules.dm) {
    return {
      text: "Add a channel the bot may read, or turn on direct messages.",
      tab: "access",
      action: "Add a channel",
    };
  }
  return [config.rules, ...Object.values(config.overrides)].every(
    (rules) => rules.receive_only,
  )
    ? {
        text: "The bot reads but does not answer yet.",
        tab: "answers",
        action: "Set answers",
      }
    : null;
}

/**
 * One channel. Its header shows its state, the next step while something is
 * missing, and what happened to the last change, over the tabs: when it
 * answers, who can use it and where, what bots may do there by themselves,
 * and its setup. It opens on the tab of a missing step. Every change saves
 * by itself; one the engine refused stays shown until it is corrected or
 * undone.
 */
export function ChannelDetail({
  connection,
  connections,
  draft,
  replaced,
  secretsBlocked,
  bots,
  labels,
  onEdit,
  onRetry,
  onUndo,
  onReplace,
  onRemove,
  onTest,
  onBack,
}: {
  readonly connection: api.Connection;
  readonly connections: readonly api.Connection[];
  readonly draft: Draft | undefined;
  /** Another device's change replaced one made here. */
  readonly replaced: boolean;
  /** Why credentials cannot be entered here, or null when they can. */
  readonly secretsBlocked: string | null;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly onEdit: (config: api.ChannelConfig) => void;
  readonly onRetry: () => void;
  readonly onUndo: () => void;
  readonly onReplace: (secrets: api.Secrets) => Promise<void>;
  readonly onRemove: () => Promise<void>;
  readonly onTest: (message: api.Incoming) => Promise<api.Decision>;
  readonly onBack: () => void;
}) {
  const base = useId();
  const backButton = useRef<HTMLButtonElement>(null);
  const [renewed, setRenewed] = useState(false);
  const config = draft?.config ?? connection.config;
  const { provider } = config;
  const chat = api.isChat(provider) ? provider : null;
  const failure = draft?.failure ?? null;
  const status = statusText(connection, config);
  const owner = labels.get(config.owner) ?? "a removed bot";
  const step = nextStep(config);
  const tabs = TABS[provider];
  const [tab, setTab] = useState<TabId>(
    () => step?.tab ?? tabs[0]?.id ?? "setup",
  );

  // The list that held the focus is gone: start at the top of the page.
  useEffect(() => {
    backButton.current?.focus();
  }, []);

  const edit = (change: Partial<api.ChannelConfig>) => {
    onEdit({ ...config, ...change });
  };

  let state = "";
  if (replaced) {
    state =
      "This channel changed on another device first. Your last change was not saved.";
  } else if (renewed) state = "Credentials replaced.";

  return (
    <SettingsPage
      title={config.name}
      description={
        provider === "outgoing"
          ? "Bots you allow post JSON to one address."
          : `${owner} ${chat === null ? "works on what another service sends" : `answers here on ${api.PROVIDERS[provider]}`}.`
      }
      action={
        <Button ref={backButton} variant="ghost" size="sm" onClick={onBack}>
          <ChevronLeft aria-hidden="true" className="size-4" />
          All channels
        </Button>
      }
      scope={
        <div id={CHANNELS_ID} className="flex scroll-m-6 flex-col gap-3">
          <div
            className="
              flex items-center gap-3 rounded-xl bg-surface-raised px-3 py-3
            "
          >
            <ChannelIcon provider={provider} />
            <div className="flex min-w-0 flex-1 flex-col items-start gap-0.5">
              <span className="text-base font-medium">
                {api.PROVIDERS[provider]}
              </span>
              {/* Beside the state, so a save never moves the page below. */}
              <span className="flex max-w-full items-center gap-2">
                <Badge variant={status.variant} dot>
                  {status.label}
                </Badge>
                <span
                  role="status"
                  className="min-w-0 truncate text-xs text-muted-foreground"
                >
                  {failure === null && draft !== undefined ? "Saving…" : ""}
                </span>
              </span>
            </div>
            <Switch
              label={`${config.name} on`}
              checked={config.enabled}
              onCheckedChange={(enabled) => {
                edit({ enabled });
              }}
            />
          </div>
          {status.help === null ? null : (
            <p className="px-1 text-sm text-muted-foreground">{status.help}</p>
          )}
          {step === null ? null : (
            <div
              className="
                flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl
                bg-warning/10 px-3 py-2
              "
            >
              <CircleAlert
                aria-hidden="true"
                className="size-4 shrink-0 text-warning"
              />
              <p
                role="status"
                className="min-w-0 flex-1 basis-1/2 text-sm text-foreground"
              >
                {step.text}
              </p>
              {step.tab === tab ? null : (
                <Button
                  size="sm"
                  onClick={() => {
                    setTab(step.tab);
                    document.getElementById(tabId(base, step.tab))?.focus();
                  }}
                >
                  {step.action}
                </Button>
              )}
            </div>
          )}
          <Problem onRetry={onRetry}>{failure}</Problem>
          {failure === null ? null : (
            <Button
              variant="ghost"
              size="sm"
              className="self-start"
              onClick={onUndo}
            >
              Undo change
            </Button>
          )}
          <p
            role="status"
            className="
              px-1 text-sm text-muted-foreground
              empty:-mt-3
            "
          >
            {state}
          </p>
          <ChannelTabs
            base={base}
            label={`Settings of ${config.name}`}
            tabs={tabs}
            active={tab}
            onChange={setTab}
          />
        </div>
      }
    >
      {chat === null ? null : (
        <>
          <ChannelPanel base={base} id="answers" active={tab === "answers"}>
            <ChannelRules
              config={config}
              onChange={onEdit}
              disabled={false}
              test={draft === undefined && config.enabled ? onTest : undefined}
            />
            <InstructionsSection
              hook={false}
              value={config.instructions}
              onCommit={(instructions) => {
                edit({ instructions });
              }}
            />
          </ChannelPanel>
          <ChannelPanel base={base} id="access" active={tab === "access"}>
            <AccessTab provider={chat} config={config} onEdit={edit} />
          </ChannelPanel>
        </>
      )}
      {provider === "incoming" ? (
        <ChannelPanel base={base} id="events" active={tab === "events"}>
          <AddressSection id={connection.id} />
          <InstructionsSection
            hook
            value={config.instructions}
            onCommit={(instructions) => {
              edit({ instructions });
            }}
          />
        </ChannelPanel>
      ) : (
        <ChannelPanel base={base} id="bots" active={tab === "bots"}>
          <BotsTab
            config={config}
            bots={bots}
            labels={labels}
            onChange={(grants) => {
              edit({ grants });
            }}
          />
        </ChannelPanel>
      )}
      <ChannelPanel base={base} id="setup" active={tab === "setup"}>
        <SetupTab
          connection={connection}
          config={config}
          owner={owner}
          bots={bots}
          labels={labels}
          problemOf={(name) =>
            api.nameProblem(name) ??
            (api.nameTaken(connections, provider, name, connection.id)
              ? "Another channel already has this name."
              : null)
          }
          secretsBlocked={secretsBlocked}
          onEdit={edit}
          onReplace={onReplace}
          onReplaced={setRenewed}
          onRemove={onRemove}
        />
      </ChannelPanel>
    </SettingsPage>
  );
}
