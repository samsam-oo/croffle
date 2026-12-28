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
  commands: "Risky commands, and files on nodes.",
  mcp: "Using tools of MCP servers and app accounts, and listing the tools of a server run by a command.",
  mcp_setup:
    "With “Manage croffle”, Auto lets the bot add and assign remote MCP servers. In your app chats, Auto also lets it view and rename connected app accounts, not change access. Auto never signs in for you.",
  computer:
    "Mouse and keyboard on a node, and browser use. Auto lets the bot use signed-in accounts without asking. It also allows direct web searches and page reads in app chats. Manual turns off direct web access and asks for each browser action. Secure forms need separate approval or an automatic Vault grant.",
  channels:
    "Risky messages and reactions, uploads, edits, deletions, pins, and platform API calls.",
  soul: "Editing or linking the bot's SOUL.",
  skills: "Enabling a skill. On Manual, learned skills stay drafts.",
  schedules: "Creating or upgrading a schedule.",
  bots: "Messaging another bot or handing it a task.",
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
  unavailable: "Approval settings are not available right now.",
  stale:
    "Could not refresh the approval settings. Showing the last loaded ones.",
  missing: "This bot's approvals are not available yet.",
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
          Auto runs an allowed action without asking; Manual asks you in the
          chat first. Changes apply from the next action, except for direct web
          access, which is set at the start of each reply.{" "}
          <PolicyStatus settings={settings} botId={botId} />
        </>
      }
    >
      <PolicyNotices settings={settings} botId={botId} texts={TEXTS} />
      {approvals === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label="Approval mode"
            description={
              shared === "auto" && approvals.mcp_setup === "manual"
                ? "Sets every action below at once, except that Auto never turns on MCP setup: it is on Manual and still asks."
                : "Sets every action below at once, except that Auto leaves MCP setup as it is."
            }
            control={
              <SettingsSelect
                aria-label="Approval mode"
                value={shared ?? "custom"}
                options={shared === null ? MIXED_OPTIONS : MODE_OPTIONS}
                onValueChange={(value) => {
                  if (isMode(value)) {
                    store.change(botId, withMode(approvals, value));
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
