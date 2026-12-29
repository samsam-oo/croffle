/**
 * What each bot may do in croffle itself, apart from its approvals: a
 * permission lets a bot ask, and every request still waits for a person,
 * except reading the bot list, and the lookups and MCP setup its approvals
 * allow on `auto`.
 * Only a person on a paired device changes one. The engine reports every
 * bot's effective permissions, with `manage` on unless explicitly disabled.
 * Loaded and saved by policyAutosave.ts.
 */
import { flag, invalid, record, type Json } from "../connection/http";
import type { PolicyRoute } from "./policyAutosave";

/** One bot's permissions, with the engine's field names. */
export type PermissionPolicy = Readonly<{
  /** It may ask to read and change croffle with `/manage`. */
  manage: boolean;
}>;

/** Exactly the known fields. */
function policy(value: Json): PermissionPolicy {
  const fields = record(value);
  if (Object.keys(fields).length !== 1) {
    throw invalid();
  }
  return { manage: flag(fields["manage"]) };
}

export const PERMISSIONS: PolicyRoute<PermissionPolicy> = {
  path: "/api/ai/permissions",
  field: "permissions",
  parse: policy,
};
