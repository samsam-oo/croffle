import { useId } from "react";

import { t, type PlainKey } from "../../i18n";
import { Choice, SettingsGroup, SettingsSection } from "../../ui";
import { ASKING_ID, botPanelHref } from "../settings/botPanels";
import { ASKING_MODES, type AskingMode } from "./askingMode";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

const MODES = {
  autonomous: {
    label: "policies.asking.autonomous",
    detail: "policies.asking.autonomous.hint",
  },
  balanced: {
    label: "policies.asking.balanced",
    detail: "policies.asking.balanced.hint",
  },
  collaborative: {
    label: "policies.asking.collaborative",
    detail: "policies.asking.collaborative.hint",
  },
} as const satisfies Readonly<
  Record<AskingMode, { readonly label: PlainKey; readonly detail: PlainKey }>
>;

/**
 * How often a bot asks the user a question, whatever its approvals are. Each
 * choice says what the engine tells the bot with it. A mode is saved at once;
 * there is no Save button.
 */
export function Asking({
  settings,
  botId,
}: {
  readonly settings: PolicySettings<AskingMode>;
  readonly botId: number;
}) {
  const name = useId();
  const { snapshot, store } = settings;
  const mode = shownPolicy(snapshot, botId);
  return (
    <SettingsSection
      id={ASKING_ID}
      href={botPanelHref(botId, ASKING_ID)}
      title={t("policies.asking")}
      busy={snapshot.stored === null && snapshot.load === "loading"}
      action={<PolicyStatus settings={settings} botId={botId} />}
      description={t("policies.asking.approvals")}
    >
      <PolicyNotices
        settings={settings}
        botId={botId}
        texts={{
          name: t("policies.asking.name"),
          unavailable: t("policies.asking.unavailable"),
          stale: t("policies.asking.stale"),
          missing: t("policies.asking.missing"),
        }}
      />
      {mode === null ? null : (
        <SettingsGroup>
          <div
            role="radiogroup"
            aria-label={t("policies.asking")}
            className="flex flex-col p-2"
          >
            {ASKING_MODES.map((value) => (
              <Choice
                key={value}
                type="radio"
                name={name}
                checked={value === mode}
                label={t(MODES[value].label)}
                detail={t(MODES[value].detail)}
                onCheckedChange={() => {
                  store.change(botId, value);
                }}
              />
            ))}
          </div>
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}
