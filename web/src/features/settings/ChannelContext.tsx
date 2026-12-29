import { duration } from "./channelPresets";
import { ChoiceRow, numberChoices, SwitchRow } from "./ChannelRows";
import { MAX_CONTEXT, OPEN_ANSWER_DEFAULTS, type Rules } from "./channels";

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

/**
 * What the bot knows of a conversation when it answers: how much, what is
 * kept for it, and what counts besides people's messages.
 */
export function ContextRows({
  rules,
  disabled,
  onChange,
}: {
  readonly rules: Rules;
  readonly disabled: boolean;
  readonly onChange: (change: Partial<Rules>) => void;
}) {
  const answers = !rules.receive_only;
  return (
    <>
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
      {answers ? (
        <SwitchRow
          label="Read platform history"
          description={
            rules.context === 0
              ? "No effect while the bot reads no messages first."
              : undefined
          }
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
          ) : undefined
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
        checked={rules.read_bots}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_bots: checked });
        }}
      />
      <SwitchRow
        label="Read webhooks and alerts"
        checked={rules.read_webhooks}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_webhooks: checked });
        }}
      />
      <SwitchRow
        label="Follow edits"
        checked={rules.read_edits}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_edits: checked });
        }}
      />
      {answers ? (
        <SwitchRow
          label="Keep up while answering"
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
