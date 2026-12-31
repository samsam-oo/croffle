import type { ReactNode } from "react";

import { useT } from "../../i18n";
import { SettingsRow, Switch } from "../../ui";
import type { ChatEvent } from "../connection";
import { Problem } from "./Problem";
import { usePreference } from "./usePreference";

export function AccountPreference({
  engineKey,
  online,
  events,
  setting,
  request,
  id,
  label,
  description,
  leading,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly events: readonly ChatEvent[] | undefined;
  readonly setting: string;
  readonly request: (key: string, enabled?: boolean) => Promise<boolean>;
  readonly id: string;
  readonly label: string;
  readonly description?: ReactNode;
  readonly leading?: ReactNode;
}) {
  const t = useT();
  const revision =
    events?.findLast(
      (event) => event.kind === "settings_changed" && event.text === setting,
    )?.cursor ?? 0n;
  const preference = usePreference(engineKey, online, revision, request);
  return (
    <>
      <SettingsRow
        id={id}
        label={label}
        description={description}
        leading={leading}
        control={
          <Switch
            label={label}
            checked={preference.value === true}
            disabled={preference.disabled || preference.value === null}
            onCheckedChange={preference.choose}
          />
        }
      />
      {!online ? (
        <p role="status" className="px-4 text-sm text-muted-foreground">
          {t("settings.offline")}
        </p>
      ) : preference.failed !== null ? (
        <Problem onRetry={preference.retry}>
          {t(
            preference.failed.change === undefined
              ? "ai.preference.loadFailed"
              : "ai.preference.saveFailed",
          )}
        </Problem>
      ) : preference.stale ? (
        <p role="status" className="px-4 text-sm text-muted-foreground">
          {t("ai.preference.loading")}
        </p>
      ) : null}
    </>
  );
}
