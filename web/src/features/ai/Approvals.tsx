import { t, type PlainKey } from "../../i18n";
import {
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { APPROVALS_ID, botPanelHref } from "../settings/botPanels";
import {
  APPROVAL_KINDS,
  approvalLabel,
  type ApprovalKind,
  type ApprovalMode,
  type ApprovalPolicy,
  sharedMode,
  withMode,
} from "./approvalPolicy";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

/** What each kind of action covers. */
const DESCRIPTIONS: Readonly<Record<ApprovalKind, PlainKey>> = {
  commands: "policies.approvals.commands.hint",
  mcp: "policies.approvals.mcp.hint",
  mcp_setup: "policies.approvals.mcpSetup.hint",
  computer: "policies.approvals.computer.hint",
  channels: "policies.approvals.channels.hint",
  soul: "policies.approvals.soul.hint",
  skills: "skills.approvals",
  schedules: "policies.approvals.schedules.hint",
  bots: "policies.approvals.bots.hint",
  manage: "policies.approvals.manage.hint",
};

function isMode(value: string): value is ApprovalMode {
  return value === "auto" || value === "manual";
}

/**
 * The Approvals section of a bot's settings: whether it asks before an action
 * it may take, with one mode for every kind of action above each kind on its
 * own. Every change is saved at once; there is no Save button.
 */
export function Approvals({
  settings,
  botId,
}: {
  readonly settings: PolicySettings<ApprovalPolicy>;
  readonly botId: number;
}) {
  const { snapshot, store } = settings;
  const approvals = shownPolicy(snapshot, botId);
  const shared = approvals === null ? null : sharedMode(approvals);
  const modes = [
    { value: "auto", label: t("policies.approvals.auto") },
    { value: "manual", label: t("policies.approvals.manual") },
  ];

  return (
    <SettingsSection
      id={APPROVALS_ID}
      href={botPanelHref(botId, APPROVALS_ID)}
      title={t("policies.approvals")}
      busy={snapshot.stored === null && snapshot.load === "loading"}
      action={<PolicyStatus settings={settings} botId={botId} />}
    >
      <PolicyNotices
        settings={settings}
        botId={botId}
        texts={{
          name: t("policies.approvals.name"),
          unavailable: t("policies.approvals.unavailable"),
          stale: t("policies.approvals.stale"),
          missing: t("policies.approvals.missing"),
        }}
      />
      {approvals === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label={t("policies.approvals.mode")}
            control={
              <SettingsSelect
                aria-label={t("policies.approvals.mode")}
                value={shared ?? "custom"}
                // Kinds that differ: Custom is shown, never offered.
                options={
                  shared === null
                    ? [
                        ...modes,
                        {
                          value: "custom",
                          label: t("policies.approvals.custom"),
                          disabled: true,
                        },
                      ]
                    : modes
                }
                onValueChange={(value) => {
                  if (isMode(value)) {
                    store.change(botId, withMode(value));
                  }
                }}
              />
            }
          />
        </SettingsGroup>
      )}
      {approvals === null ? null : (
        <SettingsGroup>
          {APPROVAL_KINDS.map((kind) => (
            <SettingsRow
              key={kind}
              label={approvalLabel(kind)}
              description={t(DESCRIPTIONS[kind])}
              control={
                <SettingsSelect
                  aria-label={approvalLabel(kind)}
                  value={approvals[kind]}
                  options={modes}
                  onValueChange={(value) => {
                    if (isMode(value)) {
                      store.change(botId, { ...approvals, [kind]: value });
                    }
                  }}
                />
              }
            />
          ))}
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}
