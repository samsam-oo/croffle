import { duration } from "./channelPresets";
import { ChoiceRow, numberChoices, SwitchRow } from "./ChannelRows";
import {
  MAX_CONTEXT,
  OPEN_ANSWER_DEFAULTS,
  PROVIDERS,
  type Rules,
} from "./channels";

const RETENTION_SECONDS = [
  0,
  3600,
  86_400,
  604_800,
  OPEN_ANSWER_DEFAULTS.retention,
];
const CONTEXT_COUNTS = [0, 5, 10, 20, 30, MAX_CONTEXT];

/** What the closed details say. */
export function contextSummary(rules: Rules): string {
  if (!rules.receive_only) {
    return rules.context === 0
      ? "None"
      : `Up to ${String(rules.context)} messages${rules.platform_history ? ", older on request" : ""}`;
  }
  return rules.retention === 0 ? "Others not kept" : duration(rules.retention);
}

/** What looking up older messages covers, needs, and is limited by. */
function historyHelp(rules: Rules, provider: "discord" | "slack"): string {
  if (rules.context === 0) {
    return "No effect while the bot reads no messages first.";
  }
  const parts = [
    `When a person asks, the bot can look up older messages of the same conversation that are still visible on ${PROVIDERS[provider]}, even from before it was connected or no longer kept here. They are sent to your AI provider.`,
    "Works without “Keep up while answering”.",
    provider === "discord"
      ? "Needs the permission Read Message History."
      : "Needs the scope channels:history, groups:history, or im:history.",
  ];
  if (rules.reply === "channel" || rules.broadcast) {
    parts.push(
      "Not for questions in a thread, because those answers also go to the channel.",
    );
  }
  return parts.join(" ");
}

/**
 * What the bot knows of a conversation when it answers: how much, what is
 * kept for it, and what counts besides people's messages.
 */
export function ContextRows({
  rules,
  provider,
  everyone,
  disabled,
  onChange,
}: {
  readonly rules: Rules;
  readonly provider: "discord" | "slack";
  /** Whether everyone may use the bot, not only those listed. */
  readonly everyone: boolean;
  readonly disabled: boolean;
  readonly onChange: (change: Partial<Rules>) => void;
}) {
  const answers = !rules.receive_only;
  const listed = everyone
    ? undefined
    : `Only those listed by ID${provider === "discord" ? " or role" : ""} on the Access tab.`;
  return (
    <>
      {answers ? (
        <ChoiceRow
          label="Messages the bot reads first"
          description={`Up to ${String(MAX_CONTEXT)} earlier messages can be sent to your AI provider with each answer.`}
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
      {answers ? (
        <SwitchRow
          label="Read platform history"
          description={historyHelp(rules, provider)}
          checked={rules.platform_history}
          disabled={disabled}
          onChange={(checked) => {
            onChange({ platform_history: checked });
          }}
        />
      ) : null}
      <ChoiceRow
        label="Keep other messages for"
        description={
          rules.retention === 0 && (rules.read_bots || rules.read_webhooks) ? (
            <span className="text-warning">
              Nothing from bots and webhooks is kept, either. Choose a time.
            </span>
          ) : rules.retention === OPEN_ANSWER_DEFAULTS.retention ? (
            `Messages that start nothing, stored on your engine as context for up to ${duration(OPEN_ANSWER_DEFAULTS.retention)}.`
          ) : (
            "Messages that start nothing, stored on your engine as context."
          )
        }
        value={rules.retention}
        choices={numberChoices(RETENTION_SECONDS, rules.retention, (value) =>
          value === 0 ? "Don’t keep" : duration(value),
        )}
        disabled={disabled}
        onChange={(retention) => {
          onChange({ retention });
        }}
      />
      <SwitchRow
        label="Read other bots"
        description={listed}
        checked={rules.read_bots}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_bots: checked });
        }}
      />
      <SwitchRow
        label="Read webhooks and alerts"
        description={listed}
        checked={rules.read_webhooks}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_webhooks: checked });
        }}
      />
      <SwitchRow
        label="Follow edits"
        description="An edited message replaces the kept one. An edit never starts an answer."
        checked={rules.read_edits}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_edits: checked });
        }}
      />
      {answers ? (
        <SwitchRow
          label="Keep up while answering"
          description={
            provider === "slack" && rules.context > 0
              ? "If something new arrives, the answer is rewritten once at most before it is posted. While answering a person, the bot can also reread this conversation."
              : "If something new arrives, the answer is rewritten once at most before it is posted."
          }
          checked={rules.live_updates}
          disabled={disabled}
          onChange={(checked) => {
            onChange({ live_updates: checked });
          }}
        />
      ) : null}
    </>
  );
}
