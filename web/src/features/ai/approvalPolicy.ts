/**
 * Per-bot approval policies: which kinds of action a bot runs at once
 * (`auto`) and which wait for an approval in the chat (`manual`). A bot
 * without a stored policy starts on `auto` for all ten kinds. For policies
 * stored before `mcp` and `mcp_setup` existed the engine reports `mcp` as
 * `commands` and `mcp_setup` as `manual`, and for ones from before `manage`
 * that as `auto` only when all they store is.
 * Changes apply from the bot's next action, or its
 * next reply for direct web access under `computer`.
 * Loaded and saved by policyAutosave.ts.
 */
import { t, type PlainKey } from "../../i18n";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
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
  "manage",
] as const;

export type ApprovalKind = (typeof APPROVAL_KINDS)[number];

const LABELS: Readonly<Record<ApprovalKind, PlainKey>> = {
  commands: "policies.approvals.commands",
  mcp: "policies.approvals.mcp",
  mcp_setup: "policies.approvals.mcpSetup",
  computer: "policies.approvals.computer",
  channels: "policies.approvals.channels",
  soul: "policies.approvals.soul",
  skills: "policies.approvals.skills",
  schedules: "policies.approvals.schedules",
  bots: "policies.approvals.bots",
  manage: "policies.approvals.manage",
};

/** What the app calls `kind`: the name itself for one it does not know. */
export function approvalLabel(kind: string): string {
  return Object.hasOwn(LABELS, kind) ? t(LABELS[kind as ApprovalKind]) : kind;
}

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
    manage: mode(fields["manage"]),
  };
}

export const APPROVALS: PolicyRoute<ApprovalPolicy> = {
  get: RpcMethod.AI_APPROVALS_GET,
  set: RpcMethod.AI_APPROVALS_SET,
  field: "approvals",
  parse: policy,
};

/** An explicit choice of one mode for every kind of action. */
export function withMode(value: ApprovalMode): ApprovalPolicy {
  return {
    commands: value,
    mcp: value,
    mcp_setup: value,
    computer: value,
    channels: value,
    soul: value,
    skills: value,
    schedules: value,
    bots: value,
    manage: value,
  };
}

/** The mode shared by every kind, or null for a mixed policy. */
export function sharedMode(approvals: ApprovalPolicy): ApprovalMode | null {
  const first = approvals[APPROVAL_KINDS[0]];
  for (const kind of APPROVAL_KINDS) {
    if (approvals[kind] !== first) {
      return null;
    }
  }
  return first;
}
