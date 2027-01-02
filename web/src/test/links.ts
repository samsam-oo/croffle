import type { AccountLink } from "../features/people/links";

/** A link as the engine lists it: one use, made now, for five minutes. */
export function accountLink(changes: Partial<AccountLink> = {}): AccountLink {
  const created_at_ms = changes.created_at_ms ?? Date.now();
  return {
    id: "1".repeat(32),
    kind: "device",
    issued_by: "a".repeat(32),
    created_at_ms,
    expires_at_ms: created_at_ms + 5 * 60_000,
    reusable: false,
    use_count: 0,
    ...changes,
  };
}
