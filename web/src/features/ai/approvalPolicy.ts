/**
 * Per-bot approval policies: which kinds of action a bot runs at once
 * (`auto`) and which wait for an approval in the chat (`manual`). A bot
 * without a stored policy follows the engine's `CROFFLE_APPROVAL_MODE`,
 * except that `mcp_setup` starts on `manual`; the engine reports every bot's
 * effective policy, with every kind also for a policy stored before `mcp` and
 * `mcp_setup` existed. Changes apply from the bot's next action, or its
 * next reply for direct web access under `computer`.
 * Loaded and saved by policyAutosave.ts.
 */
import { invalid, record, type Json } from "../connection/http";
import type { PolicyRoute } from "./policyAutosave";

export type ApprovalMode = "auto" | "manual";

/** The kinds of action a policy covers, in the order the page lists them. */
export const APPROVAL_KINDS = [
  "commands",
  "mcp",
  "mcp_setup",
  "computer",
  "channels",
  "soul",
  "skills",
  "schedules",
  "bots",
] as const;

export type ApprovalKind = (typeof APPROVAL_KINDS)[number];

/** What the app calls each kind. */
export const APPROVAL_LABELS: Readonly<Record<ApprovalKind, string>> = {
  commands: "Commands and files",
  mcp: "MCP tools",
  mcp_setup: "MCP setup",
  computer: "Computer use",
  channels: "Channel messages",
  soul: "SOUL changes",
  skills: "Skills",
  schedules: "Schedules",
  bots: "Bot handoffs",
};

/** Every kind's mode; the engine requires all of them in every write. */
export type ApprovalPolicy = Readonly<Record<ApprovalKind, ApprovalMode>>;

function mode(value: Json | undefined): ApprovalMode {
  if (value !== "auto" && value !== "manual") {
    throw invalid();
  }
  return value;
}

/** A policy naming exactly the known kinds, each `auto` or `manual`. */
function policy(value: Json): ApprovalPolicy {
  const fields = record(value);
  if (Object.keys(fields).length !== APPROVAL_KINDS.length) {
    throw invalid();
  }
  return {
    commands: mode(fields["commands"]),
    mcp: mode(fields["mcp"]),
    mcp_setup: mode(fields["mcp_setup"]),
    computer: mode(fields["computer"]),
    channels: mode(fields["channels"]),
    soul: mode(fields["soul"]),
    skills: mode(fields["skills"]),
    schedules: mode(fields["schedules"]),
    bots: mode(fields["bots"]),
  };
}

export const APPROVALS: PolicyRoute<ApprovalPolicy> = {
  path: "/api/ai/approvals",
  field: "approvals",
  parse: policy,
};

/**
 * `approvals` with every kind on `value`, except that `auto` leaves
 * `mcp_setup` as it is: only its own choice lets a bot set up MCP servers
 * without asking.
 */
export function withMode(
  approvals: ApprovalPolicy,
  value: ApprovalMode,
): ApprovalPolicy {
  return {
    commands: value,
    mcp: value,
    mcp_setup: value === "auto" ? approvals.mcp_setup : value,
    computer: value,
    channels: value,
    soul: value,
    skills: value,
    schedules: value,
    bots: value,
  };
}

/** The mode that `withMode` gives these very approvals, or null. */
export function sharedMode(approvals: ApprovalPolicy): ApprovalMode | null {
  const first = approvals[APPROVAL_KINDS[0]];
  const all = withMode(approvals, first);
  return APPROVAL_KINDS.every((kind) => approvals[kind] === all[kind])
    ? first
    : null;
}
