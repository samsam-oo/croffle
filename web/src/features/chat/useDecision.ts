import { useState } from "react";

import type { ApprovalEngine } from "./ApprovalFrame";

/**
 * This page's answer to one approval, wherever its buttons are. The first
 * decision of any device wins, so what became of it comes from the engine.
 */
export function useDecision(
  engine: Pick<ApprovalEngine, "status" | "decide" | "readOnly">,
  approvalId: bigint,
) {
  const [sent, setSent] = useState(false);
  const [seenStatus, setSeenStatus] = useState(engine.status);
  // A decision sent before a reconnect may have been lost: allow it again.
  if (seenStatus !== engine.status) {
    setSeenStatus(engine.status);
    setSent(false);
  }
  return {
    sent,
    disabled: sent || engine.status !== "online" || engine.readOnly === true,
    decide: (approve: boolean) => {
      engine.decide(approvalId, approve);
      setSent(true);
    },
  };
}
