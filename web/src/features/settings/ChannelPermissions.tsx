import { useId, useRef, useState, type ReactNode } from "react";

import {
  Button,
  Input,
  SettingsGroup,
  SettingsRow,
  SettingsSelect,
  Switch,
} from "../../ui";
import type { Bot } from "../connection";
import * as api from "./channels";
import { Expander } from "./Expander";
import { Problem } from "./Problem";

/** Shown once another device's change replaced one made here. */
export const REPLACED =
  "This channel changed on another device first. Your last change was not saved.";

/** Why a change of a channel was not saved, with what to do about it. */
export function DraftProblem({
  failure,
  onRetry,
  onUndo,
}: {
  readonly failure: string | null;
  readonly onRetry: () => void;
  readonly onUndo: () => void;
}) {
  if (failure === null) return null;
  return (
    <>
      <Problem onRetry={onRetry}>{failure}</Problem>
      <Button variant="ghost" size="sm" className="self-start" onClick={onUndo}>
        Undo change
      </Button>
    </>
  );
}

/** What the bot may do by itself on the connection. */
export function grantOf(config: api.ChannelConfig, bot: number): api.Grant {
  return config.grants.find((entry) => entry.bot === bot) ?? api.noGrant(bot);
}

/** `grants` with those of one bot replaced; a grant of nothing is dropped. */
export function withGrant(
  grants: readonly api.Grant[],
  next: api.Grant,
): readonly api.Grant[] {
  return [
    ...grants.filter((entry) => entry.bot !== next.bot),
    ...(api.grantsAny(next) ? [next] : []),
  ];
}

/** The actions with a rule of their own: the key the engine checks, its name. */
type Actions = readonly (readonly [node: string, name: string])[];

const MESSAGE_ACTIONS: Actions = [
  ["messages.rich", "Send rich messages"],
  ["messages.edit", "Edit messages"],
  ["messages.delete", "Delete messages"],
  ["messages.pin", "Pin messages"],
  ["messages.unpin", "Unpin messages"],
];

const READ_ACTIONS: Actions = [
  ["files.read", "Read attachments"],
  ["messages.link", "Get message links"],
  ["channels.info", "Read channel details"],
];

const UPLOAD = "files.upload";

/** Where an uploaded file may come from; none works without `UPLOAD`. */
const SOURCE_ACTIONS: Actions = [
  ["files.source.node", "Read files from nodes"],
  ["files.source.image", "Use chat images and screenshots"],
  ["files.source.url", "Fetch public HTTPS files"],
  ["files.source.inline", "Upload text or base64 files"],
];

/** Every raw API call that no narrower rule names. */
const PLATFORM_API = "api.*";

const RULE_OPTIONS = [
  { value: "allow", label: "Allow" },
  { value: "deny", label: "Deny" },
];

type PermissionRules = Readonly<Record<string, boolean>>;

/** What the engine does with an action no rule matches. */
function defaultPermission(
  node: string,
  grant: api.Grant,
  answering: boolean,
): boolean {
  if (answering || node.startsWith("files.source.")) return true;
  switch (node) {
    case UPLOAD:
    case "messages.rich":
      return grant.send;
    case "files.read":
    case "messages.link":
    case "channels.info":
      return grant.history;
    default:
      return false;
  }
}

function validPermissionKey(node: string): boolean {
  if (node === "*") return true;
  const name = node.endsWith(".*") ? node.slice(0, -2) : node;
  return (
    name.length > 0 &&
    name.split(".").every((segment) => /^[a-z0-9_]+$/u.test(segment))
  );
}

/** The exact rule, else the longest matching prefix, else `*`, as the engine. */
function resolvedPermission(
  node: string,
  rules: PermissionRules,
  fallback: boolean,
): boolean {
  if (Object.hasOwn(rules, node)) return rules[node] ?? false;
  const segments = node.split(".");
  for (let length = segments.length - 1; length > 0; length -= 1) {
    const rule = `${segments.slice(0, length).join(".")}.*`;
    if (Object.hasOwn(rules, rule)) return rules[rule] ?? false;
  }
  if (Object.hasOwn(rules, "*")) return rules["*"] ?? false;
  return fallback;
}

/** `config` with one rule of one bot set, or removed when `value` is null. */
function withRule(
  config: api.ChannelConfig,
  bot: number,
  node: string,
  value: boolean | null,
): api.ChannelConfig {
  const key = String(bot);
  const rules = config.permissions?.[key] ?? {};
  const next =
    value === null
      ? Object.fromEntries(
          Object.entries(rules).filter(([known]) => known !== node),
        )
      : { ...rules, [node]: value };
  return {
    ...config,
    permissions: Object.fromEntries([
      ...Object.entries(config.permissions ?? {}).filter(
        ([known]) => known !== key,
      ),
      ...(Object.keys(next).length > 0 ? [[key, next] as const] : []),
    ]),
  };
}

/** What the switch of the raw API covers, and what limits it right now. */
function platformApiText(
  config: api.ChannelConfig,
  rules: PermissionRules,
  allowed: boolean,
): string {
  const service = api.PROVIDERS[config.provider];
  const parts = [
    `Anything the bot token can do on ${service}, admin actions included, even if turned off above.`,
  ];
  const exceptions = Object.entries(rules).filter(
    ([node, value]) =>
      node.startsWith("api.") && node !== PLATFORM_API && value !== allowed,
  ).length;
  if (exceptions > 0) {
    const one = exceptions === 1;
    const effect = allowed
      ? `${one ? "blocks" : "block"} some`
      : `${one ? "allows" : "allow"} more`;
    parts.push(
      `Except ${String(exceptions)} ${one ? "rule" : "rules"} below that ${effect}.`,
    );
  }
  if (!config.all_rooms || config.blocked_rooms.length > 0) {
    parts.push(
      "Not usable now: this connection must allow all channels and block none.",
    );
  }
  return parts.join(" ");
}

/** Actions of one purpose, under their title. */
function ActionGroup({
  title,
  children,
}: {
  readonly title: string;
  readonly children: ReactNode;
}) {
  return (
    <SettingsGroup>
      <fieldset className="flex min-w-0 flex-col">
        <legend className="px-3 pt-2 text-sm font-semibold">{title}</legend>
        {children}
      </fieldset>
    </SettingsGroup>
  );
}

/** Whether the bot may do one thing; `onReset` drops the rule that says so. */
function ActionRow({
  name,
  description,
  allowed,
  disabled = false,
  onChange,
  onReset,
}: {
  readonly name: string;
  readonly description?: string | undefined;
  readonly allowed: boolean;
  readonly disabled?: boolean;
  readonly onChange: (allowed: boolean) => void;
  /** Absent while the action follows its default. */
  readonly onReset?: (() => void) | undefined;
}) {
  const control = useRef<HTMLSpanElement>(null);
  return (
    <SettingsRow
      label={name}
      description={description}
      control={
        <span ref={control} className="flex items-center gap-2">
          {onReset === undefined ? null : (
            <Button
              variant="ghost"
              size="sm"
              aria-label={`Reset ${name}`}
              title="Use the default"
              onClick={() => {
                // The button goes away with the rule.
                control.current
                  ?.querySelector<HTMLElement>('[role="switch"]')
                  ?.focus();
                onReset();
              }}
            >
              Reset
            </Button>
          )}
          <Switch
            label={name}
            checked={allowed}
            disabled={disabled}
            onCheckedChange={onChange}
          />
        </span>
      }
    />
  );
}

/** One rule by its key; removed, its actions follow broader ones again. */
function RuleRow({
  node,
  allowed,
  onChange,
  onRemove,
}: {
  readonly node: string;
  readonly allowed: boolean;
  readonly onChange: (allowed: boolean) => void;
  readonly onRemove: () => void;
}) {
  return (
    <SettingsRow
      label={<code className="text-sm wrap-anywhere">{node}</code>}
      control={
        <>
          <SettingsSelect
            aria-label={`Rule for ${node}`}
            value={allowed ? "allow" : "deny"}
            options={RULE_OPTIONS}
            onValueChange={(value) => {
              onChange(value === "allow");
            }}
          />
          <Button
            variant="ghost"
            size="sm"
            aria-label={`Remove ${node}`}
            onClick={onRemove}
          >
            Remove
          </Button>
        </>
      }
    />
  );
}

/** Every rule of the bot by its key, wildcards included. */
function AdvancedRules({
  rules,
  onRule,
}: {
  readonly rules: PermissionRules;
  readonly onRule: (node: string, value: boolean | null) => void;
}) {
  const errorId = useId();
  const field = useRef<HTMLInputElement>(null);
  // Kept here, so that closing the rules does not lose what was typed.
  const [node, setNode] = useState("");
  const [mode, setMode] = useState<"allow" | "deny">("allow");
  const [error, setError] = useState<string | null>(null);
  const entries = Object.entries(rules).sort(([a], [b]) => (a < b ? -1 : 1));
  const add = () => {
    const key = node.trim();
    if (!validPermissionKey(key)) {
      setError(
        key.length === 0
          ? "Enter a permission key."
          : "Use lowercase dot-separated letters, digits, or underscores; only a final .* wildcard or * is allowed.",
      );
      field.current?.focus();
      return;
    }
    onRule(key, mode === "allow");
    setNode("");
    setError(null);
  };
  return (
    <Expander
      label="Advanced rules"
      value={
        entries.length === 0
          ? "None"
          : `${String(entries.length)} ${entries.length === 1 ? "rule" : "rules"}`
      }
    >
      <p className="px-3 py-2 text-sm text-muted-foreground">
        For single API calls and wildcards. An exact key wins, then the longest{" "}
        <code>.*</code> prefix, then <code>*</code>, then the default. Send,
        React, and Read history take no rules.
      </p>
      {entries.map(([key, allowed]) => (
        <RuleRow
          key={key}
          node={key}
          allowed={allowed}
          onChange={(value) => {
            onRule(key, value);
          }}
          onRemove={() => {
            // The button goes away with the rule.
            field.current?.focus();
            onRule(key, null);
          }}
        />
      ))}
      <div className="flex flex-wrap items-end gap-2 px-3 py-2">
        <label
          className="
            flex min-w-0 flex-1 flex-col gap-1 text-sm
            max-sm:basis-full
          "
        >
          Permission key
          <Input
            ref={field}
            placeholder="messages.* or api.chat.postmessage"
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            aria-invalid={error !== null}
            aria-describedby={error === null ? undefined : errorId}
            value={node}
            onChange={(event) => {
              setNode(event.target.value);
              setError(null);
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                add();
              }
            }}
          />
        </label>
        <SettingsSelect
          aria-label="Rule"
          value={mode}
          options={RULE_OPTIONS}
          onValueChange={(value) => {
            setMode(value === "deny" ? "deny" : "allow");
          }}
        />
        <Button variant="secondary" size="sm" onClick={add}>
          Add rule
        </Button>
        {error === null ? null : (
          <p
            id={errorId}
            role="alert"
            className="w-full text-sm text-destructive"
          >
            {error}
          </p>
        )}
      </div>
    </Expander>
  );
}

/**
 * What one bot may do through one Discord or Slack connection, as the
 * `SettingsGroup`s of a section. Each switch shows what holds now; using it
 * writes a rule for that action alone, and Reset drops the rule again. A
 * change keeps the grants and rules of every other bot. Key it by connection
 * and bot, so that a rule being typed stays with them.
 */
export function ChannelPermissionEditor({
  config,
  bot,
  onChange,
}: {
  readonly config: api.ChannelConfig;
  readonly bot: Bot;
  readonly onChange: (next: api.ChannelConfig) => void;
}) {
  const rules: PermissionRules = config.permissions?.[String(bot.id)] ?? {};
  const grant = grantOf(config, bot.id);
  const answering = bot.id === config.owner;
  const allows = (node: string) =>
    resolvedPermission(node, rules, defaultPermission(node, grant, answering));
  const uploads = allows(UPLOAD);
  const setGrant = (change: Partial<api.Grant>) => {
    onChange({
      ...config,
      grants: withGrant(config.grants, { ...grant, ...change }),
    });
  };
  const setRule = (node: string, value: boolean | null) => {
    onChange(withRule(config, bot.id, node, value));
  };
  const action = (
    node: string,
    name: string,
    {
      description,
      available = true,
    }: { readonly description?: string; readonly available?: boolean } = {},
  ) => (
    <ActionRow
      key={node}
      name={name}
      description={description}
      allowed={available && allows(node)}
      disabled={!available}
      onChange={(allowed) => {
        setRule(node, allowed);
      }}
      onReset={
        Object.hasOwn(rules, node)
          ? () => {
              setRule(node, null);
            }
          : undefined
      }
    />
  );
  return (
    <>
      <ActionGroup title="Messages">
        <ActionRow
          name="Send"
          description="When a chat or a schedule asks. Answering people needs no permission."
          allowed={grant.send}
          onChange={(send) => {
            setGrant({ send });
          }}
        />
        <ActionRow
          name="React"
          allowed={grant.react}
          onChange={(react) => {
            setGrant({ react });
          }}
        />
        {MESSAGE_ACTIONS.map(([node, name]) => action(node, name))}
      </ActionGroup>
      <ActionGroup title="Reading">
        <ActionRow
          name="Read history"
          description={`Older messages on ${api.PROVIDERS[config.provider]}, never direct messages. They go to the bot’s AI provider.`}
          allowed={grant.history}
          onChange={(history) => {
            setGrant({ history });
          }}
        />
        {READ_ACTIONS.map(([node, name]) => action(node, name))}
      </ActionGroup>
      <ActionGroup title="Files">
        {action(UPLOAD, "Upload files", {
          description: uploads
            ? "From the sources turned on below."
            : "Turn this on to choose where files may come from.",
        })}
        {SOURCE_ACTIONS.map(([node, name]) =>
          action(node, name, { available: uploads }),
        )}
      </ActionGroup>
      <ActionGroup title="Full access">
        {action(PLATFORM_API, "Platform API", {
          description: platformApiText(config, rules, allows(PLATFORM_API)),
        })}
      </ActionGroup>
      <SettingsGroup>
        <AdvancedRules rules={rules} onRule={setRule} />
      </SettingsGroup>
    </>
  );
}
