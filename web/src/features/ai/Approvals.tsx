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

/** What each kind of action covers. */
const DESCRIPTIONS: Readonly<Record<ApprovalKind, string>> = {
  commands: "Risky commands and file access on nodes.",
  mcp: "Call server and app tools. List tools on command-based servers.",
  mcp_setup:
    "Requires “Manage croffle”. Add or assign remote servers; in your app chats, view and rename connected app accounts. No automatic sign-in or account access changes.",
  computer:
    "Auto: node input, signed-in browser actions and direct web searches and reads in app chats. Without asking, the bot can fill or submit automatic Vault items and, in private direct chats, the only matching login from a connection you grant it. Site scripts can read values filled on the page. Manual: per-action approval, no direct web.",
  channels:
    "Risky posts and reactions, uploads, edits, deletions, pins and platform API calls.",
  soul: "Edit or link SOUL.",
  skills: "Enable skills. Manual keeps learned skills as drafts.",
  schedules: "Create or upgrade schedules.",
  bots: "Message or delegate to another bot.",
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
  stale: "Refresh failed. Showing previous settings.",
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
      description={
        <>
          Auto (the default) runs without asking. Manual asks in chat. Changes
          apply to the next allowed action (next reply for direct web access).{" "}
          <PolicyStatus settings={settings} botId={botId} />
        </>
      }
    >
      <PolicyNotices settings={settings} botId={botId} texts={TEXTS} />
      {approvals === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label="Approval mode"
            description="Sets all nine, including MCP setup. With “Manage croffle” and app tools on, Auto lets anyone the bot answers on Discord or Slack connect it to remote MCP servers."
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
              description={DESCRIPTIONS[kind]}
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
