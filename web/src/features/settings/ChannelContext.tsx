import { t } from "../../i18n";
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
    if (rules.context === 0) return t("channelRules.none");
    return t(
      rules.platform_history
        ? "channelRules.context.summaryOlder"
        : "channelRules.context.summary",
      { count: rules.context },
    );
  }
  return rules.retention === 0
    ? t("channelRules.context.notKept")
    : duration(rules.retention);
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
          label={t("channelRules.context.first")}
          value={rules.context}
          choices={numberChoices(CONTEXT_COUNTS, rules.context, (value) =>
            value === 0
              ? t("channelRules.none")
              : t("channelRules.context.upTo", { count: value }),
          )}
          disabled={disabled}
          onChange={(context) => {
            onChange({ context });
          }}
        />
      ) : null}
      {answers ? (
        <SwitchRow
          label={t("channelRules.context.history")}
          description={
            rules.context === 0
              ? t("channelRules.context.history.noEffect")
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
        label={t("channelRules.context.keep")}
        description={
          rules.retention === 0 && (rules.read_bots || rules.read_webhooks) ? (
            <span className="text-warning">
              {t("channelRules.context.keep.nothing")}
            </span>
          ) : undefined
        }
        value={rules.retention}
        choices={numberChoices(RETENTION_SECONDS, rules.retention, (value) =>
          value === 0 ? t("channelRules.context.keep.never") : duration(value),
        )}
        disabled={disabled}
        onChange={(retention) => {
          onChange({ retention });
        }}
      />
      <SwitchRow
        label={t("channelRules.context.bots")}
        checked={rules.read_bots}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_bots: checked });
        }}
      />
      <SwitchRow
        label={t("channelRules.context.webhooks")}
        checked={rules.read_webhooks}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_webhooks: checked });
        }}
      />
      <SwitchRow
        label={t("channelRules.context.edits")}
        checked={rules.read_edits}
        disabled={disabled}
        onChange={(checked) => {
          onChange({ read_edits: checked });
        }}
      />
      {answers ? (
        <SwitchRow
          label={t("channelRules.context.live")}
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
