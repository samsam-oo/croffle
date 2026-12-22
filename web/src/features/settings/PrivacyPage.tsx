import { useState } from "react";

import {
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  Switch,
} from "../../ui";
import { Problem } from "./Problem";
import { REPORT_CONTENTS } from "./TelemetryNotice";
import type { Telemetry } from "./useTelemetry";

/**
 * The engine-wide usage and crash report choice. A change is sent at once;
 * a failed save can be sent again from here.
 */
export function PrivacyPage({ telemetry }: { readonly telemetry: Telemetry }) {
  const { state, stale } = telemetry;
  /** Only a choice the engine confirmed shows as on or can be changed. */
  const known = state !== null && stale === undefined;
  /** The choice last sent, so a failed save can be retried as it was. */
  const [attempt, setAttempt] = useState<boolean | null>(null);

  let description: string;
  if (state === null) {
    description = "Not available from this engine. Nothing is sent.";
  } else if (stale === "offline") {
    description = "Connect to the engine to change this. Nothing is sent.";
  } else if (stale === "failed") {
    description = "Could not check the current choice. Nothing is sent.";
  } else if (state.configured) {
    description = "The choice applies to every paired device.";
  } else {
    description = "This engine has no report endpoint, so nothing is sent.";
  }
  const choose = (enabled: boolean) => {
    setAttempt(enabled);
    telemetry.choose(enabled);
  };

  return (
    <SettingsPage
      title="Privacy"
      description="What this engine shares with the croffle project."
    >
      <SettingsSection title="Diagnostics" description={REPORT_CONTENTS}>
        <SettingsGroup>
          <SettingsRow
            id="reports"
            label="Usage and crash reports"
            description={description}
            control={
              <Switch
                label="Send usage and crash reports"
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
          {telemetry.failed ? "Could not save the choice." : null}
        </Problem>
      </SettingsSection>
    </SettingsPage>
  );
}
