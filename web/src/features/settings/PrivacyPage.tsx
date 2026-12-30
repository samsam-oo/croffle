import { useState } from "react";

import { useT } from "../../i18n";
import { SettingsGroup, SettingsRow, SettingsSection, Switch } from "../../ui";
import { Problem } from "./Problem";
import type { Telemetry } from "./useTelemetry";

/**
 * The engine-wide usage and crash report choice. A change is sent at once;
 * a failed save can be sent again from here.
 */
export function PrivacyPage({ telemetry }: { readonly telemetry: Telemetry }) {
  const t = useT();
  const { state, stale } = telemetry;
  /** Only a choice the engine confirmed shows as on or can be changed. */
  const known = state !== null && stale === undefined;
  /** The choice last sent, so a failed save can be retried as it was. */
  const [attempt, setAttempt] = useState<boolean | null>(null);

  let description: string | undefined;
  if (state === null) {
    description = t("settings.privacy.unavailable");
  } else if (stale === "offline") {
    description = t("settings.offline");
  } else if (stale === "failed") {
    description = t("settings.privacy.unchecked");
  } else if (!state.configured) {
    description = t("settings.privacy.noEndpoint");
  }
  const choose = (enabled: boolean) => {
    setAttempt(enabled);
    telemetry.choose(enabled);
  };

  return (
    <SettingsSection
      title={t("settings.privacy")}
      description={t("ai.privacy.note")}
    >
      <SettingsGroup>
        <SettingsRow
          id="reports"
          label={t("settings.item.reports")}
          description={description ?? t("ai.privacy.hint")}
          control={
            <Switch
              label={t("settings.privacy.send")}
              checked={known && state.asked && state.enabled}
              disabled={!known || telemetry.saving}
              onCheckedChange={choose}
            />
          }
        />
      </SettingsGroup>
      <Problem
        onRetry={
          attempt === null
            ? undefined
            : () => {
                telemetry.choose(attempt);
              }
        }
      >
        {telemetry.failed ? t("settings.privacy.saveFailed") : null}
      </Problem>
    </SettingsSection>
  );
}
