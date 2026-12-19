import { useState } from "react";

import { Button, Checkbox } from "../../ui";
import { Notice } from "../shell/Notice";
import type { Telemetry } from "./useTelemetry";

export const REPORT_CONTENTS =
  "Each report holds only the app version and whether the app opened or crashed: never messages, keys, device IDs, or error details.";

/**
 * The first-use question, until any paired device answers it for the
 * engine. Reports stay off until then; the answer starts checked.
 */
export function TelemetryNotice({
  telemetry,
}: {
  readonly telemetry: Telemetry;
}) {
  const [share, setShare] = useState(true);
  const { state } = telemetry;
  if (state === null || state.asked) {
    return null;
  }
  return (
    <Notice
      tone="neutral"
      role="region"
      label="Share usage and crash reports?"
      actions={
        <>
          <Checkbox
            label="Send usage and crash reports"
            checked={share}
            onCheckedChange={setShare}
            disabled={telemetry.saving}
          />
          <Button
            size="sm"
            disabled={telemetry.saving}
            onClick={() => {
              telemetry.answer(share);
            }}
          >
            Save choice
          </Button>
        </>
      }
    >
      Help improve croffle with anonymous usage and crash reports?{" "}
      {REPORT_CONTENTS}{" "}
      {state.configured
        ? "Change it any time in Settings."
        : "This engine has no report endpoint, so nothing is sent until its operator sets one. Change it any time in Settings."}
      {telemetry.failed ? " Could not save the choice. Try again." : null}
    </Notice>
  );
}
