import { useState } from "react";

import { useT } from "../../i18n";
import { Button, Checkbox } from "../../ui";
import { Notice } from "../shell/Notice";
import type { Telemetry } from "./useTelemetry";

/**
 * The first-use question, until any paired device answers it for the
 * engine. Reports stay off until then; the answer starts checked.
 */
export function TelemetryNotice({
  telemetry,
}: {
  readonly telemetry: Telemetry;
}) {
  const t = useT();
  const [share, setShare] = useState(true);
  const { state } = telemetry;
  if (state === null || state.asked) {
    return null;
  }
  // The question stays while the engine cannot be asked; the answer waits.
  const disabled = telemetry.saving || telemetry.stale !== undefined;
  return (
    <Notice
      label={t("settings.privacy.question")}
      lead={t("settings.privacy.question.anonymous")}
      actions={
        <>
          <Checkbox
            label={t("settings.privacy.send")}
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
            {t("settings.privacy.question.save")}
          </Button>
        </>
      }
    >
      {t("settings.privacy.question.detail")}
      {telemetry.failed
        ? ` ${t("settings.privacy.question.saveFailed")}`
        : null}
    </Notice>
  );
}
