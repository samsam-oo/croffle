import { ChevronDownIcon } from "lucide-react";
import {
  useEffect,
  useId,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";

import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  cn,
} from "../../ui";
import type { Bot } from "../connection";
import {
  APPROVAL_KINDS,
  type ApprovalAutosave,
  type ApprovalKind,
  type ApprovalMode,
  type ApprovalsSnapshot,
  type SaveState,
  sharedMode,
  shownPolicy,
  uniform,
} from "./approvalPolicy";

/** The approval policies of one engine's bots and their autosave. */
export interface ApprovalSettings {
  readonly snapshot: ApprovalsSnapshot;
  readonly store: ApprovalAutosave;
}

/**
 * Loads every bot's approval policy into `store` when mounted, when another
 * device changes one (`revision`), and when the bots change. The store
 * outlives the page, so switching bots mid-save still finishes the write,
 * and coming back shows the last policies while they load again.
 */
export function useApprovals(
  store: ApprovalAutosave,
  revision: bigint,
  bots: readonly Bot[],
): ApprovalSettings {
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot);
  const ids = bots.map((bot) => bot.id).join(",");

  useEffect(() => {
    store.load();
  }, [store, revision, ids]);

  return useMemo(() => ({ store, snapshot }), [store, snapshot]);
}

/** How the page names a kind of action and what it covers. */
interface KindText {
  readonly label: string;
  readonly description: string;
}

const KINDS: Readonly<Record<ApprovalKind, KindText>> = {
  commands: {
    label: "Commands and files",
    description:
      "Risky commands, file reads and writes on nodes, and MCP tool calls.",
  },
  computer: {
    label: "Computer use",
    description: "Mouse and keyboard input on a node, and all browser use.",
  },
  channels: {
    label: "Channel messages",
    description: "Risky messages and reactions in channels.",
  },
  soul: {
    label: "SOUL changes",
    description: "Editing or linking the bot's SOUL.",
  },
  skills: {
    label: "Skills",
    description: "Enabling a skill.",
  },
  schedules: {
    label: "Schedules",
    description: "Creating or upgrading a schedule.",
  },
  bots: {
    label: "Bot handoffs",
    description: "Messaging another bot or handing it a task.",
  },
};

const MODES: Readonly<Record<ApprovalMode, string>> = {
  auto: "Auto",
  manual: "Manual",
};

const STATUS: Readonly<Record<SaveState["kind"], string>> = {
  idle: "",
  saving: "Saving…",
  saved: "Saved.",
  replaced: "Changed on another device.",
  failed: "",
};

function isMode(value: string): value is ApprovalMode {
  return value === "auto" || value === "manual";
}

function ModeOptions() {
  return (
    <>
      <option value="auto">{MODES.auto}</option>
      <option value="manual">{MODES.manual}</option>
    </>
  );
}

/**
 * The Approvals section of a bot's settings: one mode for every kind of
 * action, or each kind on its own under "Customize approvals". Every change
 * is saved at once; there is no Save button.
 */
export function Approvals({
  settings,
  botId,
}: {
  readonly settings: ApprovalSettings;
  readonly botId: number;
}) {
  const { snapshot, store } = settings;
  const [expanded, setExpanded] = useState(false);
  const kindsId = useId();
  const approvals = shownPolicy(snapshot, botId);
  const edit = snapshot.edits.get(botId);
  const failed = edit?.state.kind === "failed" ? edit.state.message : null;
  const loadRetry = (
    <Button
      size="sm"
      variant="secondary"
      aria-label="Retry loading approvals"
      onClick={store.load}
    >
      Retry
    </Button>
  );

  return (
    <SettingsSection
      id="approvals"
      title="Approvals"
      busy={snapshot.stored === null && snapshot.load === "loading"}
      description={
        <>
          Auto runs an action without asking; Manual waits for an approval in
          the chat. Changes apply from the bot&apos;s next action.{" "}
          <span role="status">{STATUS[edit?.state.kind ?? "idle"]}</span>
        </>
      }
    >
      {snapshot.stored === null ? (
        <SettingsGroup>
          <SettingsRow
            label={
              snapshot.load === "failed" ? (
                <span role="alert">
                  Approval settings are not available right now.
                </span>
              ) : (
                "Loading…"
              )
            }
            control={snapshot.load === "failed" ? loadRetry : null}
          />
        </SettingsGroup>
      ) : null}
      {snapshot.stored !== null &&
      (snapshot.load === "failed" || failed !== null) ? (
        <SettingsGroup>
          {snapshot.load === "failed" ? (
            <SettingsRow
              label={
                <span role="alert">
                  Could not refresh the approval settings. Showing the last
                  loaded ones.
                </span>
              }
              control={loadRetry}
            />
          ) : null}
          {failed === null ? null : (
            <SettingsRow
              label={<span role="alert">{failed}</span>}
              control={
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label="Retry saving approvals"
                  onClick={() => {
                    store.retry(botId);
                  }}
                >
                  Retry
                </Button>
              }
            />
          )}
        </SettingsGroup>
      ) : null}
      {snapshot.stored !== null && approvals === null ? (
        <SettingsGroup>
          <SettingsRow
            label="This bot's approvals are not available yet."
            control={null}
          />
        </SettingsGroup>
      ) : null}
      {approvals === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label="Approval mode"
            description="Sets every kind of action at once."
            control={
              <SettingsSelect
                aria-label="Approval mode"
                value={sharedMode(approvals) ?? "custom"}
                onChange={(event) => {
                  const value = event.target.value;
                  if (isMode(value)) {
                    store.change(botId, uniform(value));
                  }
                }}
              >
                <ModeOptions />
                {sharedMode(approvals) === null ? (
                  <option value="custom" disabled>
                    Custom
                  </option>
                ) : null}
              </SettingsSelect>
            }
          />
          <SettingsRow
            label="Each action"
            description="Choose Auto or Manual for each kind of action."
            control={
              <Button
                size="sm"
                variant="secondary"
                aria-expanded={expanded}
                aria-controls={expanded ? kindsId : undefined}
                onClick={() => {
                  setExpanded((shown) => !shown);
                }}
              >
                Customize approvals
                <ChevronDownIcon
                  aria-hidden="true"
                  className={cn(
                    `
                      size-4 shrink-0 transition-transform duration-150
                      ease-standard
                    `,
                    expanded && "rotate-180",
                  )}
                />
              </Button>
            }
          />
        </SettingsGroup>
      )}
      {approvals === null || !expanded ? null : (
        <SettingsGroup id={kindsId}>
          {APPROVAL_KINDS.map((kind) => (
            <SettingsRow
              key={kind}
              label={KINDS[kind].label}
              description={KINDS[kind].description}
              control={
                <SettingsSelect
                  aria-label={KINDS[kind].label}
                  value={approvals[kind]}
                  onChange={(event) => {
                    const value = event.target.value;
                    if (isMode(value)) {
                      store.change(botId, { ...approvals, [kind]: value });
                    }
                  }}
                >
                  <ModeOptions />
                </SettingsSelect>
              }
            />
          ))}
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}
