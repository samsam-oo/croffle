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
  // The question stays while the engine cannot be asked; the answer waits.
  const disabled = telemetry.saving || telemetry.stale !== undefined;
  return (
    <Notice
      label="Share usage and crash reports?"
      lead="Share anonymous usage and crash reports?"
      actions={
        <>
          <Checkbox
            label="Send usage and crash reports"
            checked={share}
            onCheckedChange={setShare}
            disabled={disabled}
          />
          <Button
            size="sm"
            disabled={disabled}
            onClick={() => {
              telemetry.answer(share);
            }}
          >
            Save choice
          </Button>
        </>
      }
    >
      {REPORT_CONTENTS}{" "}
      {state.configured
        ? "Change it later in Settings."
        : "This engine has no report endpoint, so nothing is sent until its operator sets one."}
      {telemetry.failed ? " Could not save the choice. Try again." : null}
    </Notice>
  );
}
