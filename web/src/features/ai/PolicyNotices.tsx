import { t, type PlainKey } from "../../i18n";
import { Button, SettingsGroup, SettingsRow } from "../../ui";
import type { Policy, SaveState } from "./policyAutosave";
import type { PolicySettings } from "./usePolicies";

/** What a section says while its policy cannot be shown or saved. */
export interface PolicyTexts {
  /** What the Retry buttons name, as in "Retry loading approvals". */
  readonly name: string;
  readonly unavailable: string;
  readonly stale: string;
  /** The engine has none for this bot yet. */
  readonly missing: string;
}

const STATUS: Readonly<Record<SaveState["kind"], PlainKey | null>> = {
  idle: null,
  saving: "ai.policy.saving",
  saved: "ai.policy.saved",
  replaced: "ai.policy.replaced",
  failed: null,
};

/** The outcome of the bot's newest change, announced as it changes. */
export function PolicyStatus<T extends Policy>({
  settings,
  botId,
}: {
  readonly settings: PolicySettings<T>;
  readonly botId: number;
}) {
  const status =
    STATUS[settings.snapshot.edits.get(botId)?.state.kind ?? "idle"];
  return (
    <span role="status" className="text-sm text-muted-foreground">
      {status === null ? "" : t(status)}
    </span>
  );
}

/**
 * Above the controls of a section: that its policies still load, or could
 * not be loaded, refreshed, or saved, with a Retry, or that the engine has
 * none for this bot. Nothing while all is well.
 */
export function PolicyNotices<T extends Policy>({
  settings: { snapshot, store },
  botId,
  texts,
}: {
  readonly settings: PolicySettings<T>;
  readonly botId: number;
  readonly texts: PolicyTexts;
}) {
  const unloadable = snapshot.load === "failed";
  const loadRetry = (
    <Button
      size="sm"
      variant="secondary"
      aria-label={t("ai.policy.retryLoading", { name: texts.name })}
      onClick={store.load}
    >
      {t("ai.policy.retry")}
    </Button>
  );
  if (snapshot.stored === null) {
    return (
      <SettingsGroup>
        <SettingsRow
          label={
            unloadable ? (
              <span role="alert">{texts.unavailable}</span>
            ) : (
              t("common.loading")
            )
          }
          control={unloadable ? loadRetry : null}
        />
      </SettingsGroup>
    );
  }
  const state = snapshot.edits.get(botId)?.state;
  const failed = state?.kind === "failed" ? state.message : null;
  return (
    <>
      {unloadable || failed !== null ? (
        <SettingsGroup>
          {unloadable ? (
            <SettingsRow
              label={<span role="alert">{texts.stale}</span>}
              control={loadRetry}
            />
          ) : null}
          {failed === null ? null : (
            <SettingsRow
              label={<span role="alert">{t(failed)}</span>}
              control={
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label={t("ai.policy.retrySaving", { name: texts.name })}
                  onClick={() => {
                    store.retry(botId);
                  }}
                >
                  {t("ai.policy.retry")}
                </Button>
              }
            />
          )}
        </SettingsGroup>
      ) : null}
      {snapshot.stored.has(botId) ? null : (
        <SettingsGroup>
          <SettingsRow label={texts.missing} control={null} />
        </SettingsGroup>
      )}
    </>
  );
}
