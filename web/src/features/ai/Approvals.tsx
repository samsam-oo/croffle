import { t } from "../../i18n";
import {
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { APPROVALS_ID, botPanelHref } from "../settings/botPanels";
import {
  APPROVAL_KINDS,
  APPROVAL_LABELS,
  type ApprovalKind,
  type ApprovalMode,
  type ApprovalPolicy,
  sharedMode,
  withMode,
} from "./approvalPolicy";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus, type PolicyTexts } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

/** What each kind of action covers; `skills` is in the app's language. */
const DESCRIPTIONS: Readonly<Record<Exclude<ApprovalKind, "skills">, string>> =
  {
    commands: "Risky commands and file access on nodes.",
    mcp: "Server and app tool calls.",
    mcp_setup: "Add or assign servers, rename app accounts.",
    computer: "Node input, signed-in browsing and web access.",
    channels: "Risky posts, uploads, edits, deletions and platform API calls.",
    soul: "Edit or link SOUL.",
    schedules: "Create or upgrade schedules.",
    bots: "Message or delegate to another bot.",
    manage: "Change bots, models, nodes, channels and other settings.",
  };

const MODE_OPTIONS: readonly {
  readonly value: ApprovalMode;
  readonly label: string;
}[] = [
  { value: "auto", label: "Auto" },
  { value: "manual", label: "Manual" },
];

/** The modes of a policy whose kinds differ: Custom is shown, never offered. */
const MIXED_OPTIONS = [
  ...MODE_OPTIONS,
  { value: "custom", label: "Custom", disabled: true },
];

const TEXTS: PolicyTexts = {
  name: "approvals",
  unavailable: "Could not load approvals.",
  stale: "Could not refresh approvals.",
  missing: "No approval settings for this bot yet.",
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

  return (
    <SettingsSection
      id={APPROVALS_ID}
      href={botPanelHref(botId, APPROVALS_ID)}
      title="Approvals"
      busy={snapshot.stored === null && snapshot.load === "loading"}
      action={<PolicyStatus settings={settings} botId={botId} />}
    >
      <PolicyNotices settings={settings} botId={botId} texts={TEXTS} />
      {approvals === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label="Approval mode"
            control={
              <SettingsSelect
                aria-label="Approval mode"
                value={shared ?? "custom"}
                options={shared === null ? MIXED_OPTIONS : MODE_OPTIONS}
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
              label={APPROVAL_LABELS[kind]}
              description={
                kind === "skills" ? t("skills.approvals") : DESCRIPTIONS[kind]
              }
              control={
                <SettingsSelect
                  aria-label={APPROVAL_LABELS[kind]}
                  value={approvals[kind]}
                  options={MODE_OPTIONS}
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
