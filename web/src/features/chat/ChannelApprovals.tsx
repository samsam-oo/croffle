import { useMemo, useState, useSyncExternalStore } from "react";

import type { Engine } from "../connection";
import { CHANNEL_APPROVALS_ID } from "../shell/navigation";
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "../../ui";
import { ApprovalCard } from "./ApprovalCard";
import { approvedFlow, type ManageFlow } from "./manageFlow";
import { buildTimeline, type Item } from "./timeline";

/** Closes a request approved here, once nothing of it runs or waits. */
function CloseButton({
  flow,
  onClose,
}: {
  readonly flow: ManageFlow;
  readonly onClose: () => void;
}) {
  const { step, follow } = useSyncExternalStore(flow.subscribe, flow.snapshot);
  const busy =
    step === "sending" ||
    step === "loading" ||
    follow?.state === "waiting" ||
    follow?.state === "verifying";
  return busy ? null : (
    <Button variant="outline" size="sm" className="self-end" onClick={onClose}>
      Close
    </Button>
  );
}

/**
 * Pending channel-session approvals, delivered without their hidden sessions.
 * A change of croffle that this page approved stays until it is closed: only
 * here is its sign-in link, or why it failed.
 */
export function ChannelApprovals({
  engine,
  inbox = false,
  target = null,
}: {
  readonly engine: Engine;
  readonly inbox?: boolean;
  readonly target?: string | null;
}) {
  const [closed, setClosed] = useState<ReadonlySet<bigint>>(new Set());
  const approvals = useMemo(
    () =>
      // The server projects only channel approval events to the zero session;
      // all channel transcript and tool events remain hidden.
      buildTimeline(engine.events, 0n).filter(
        (item): item is Extract<Item, { type: "approval" }> =>
          item.type === "approval" &&
          (item.decision === null ||
            (!closed.has(item.approvalId) &&
              approvedFlow(engine.key, item.approvalId) !== null)),
      ),
    [engine.events, engine.key, closed],
  );
  // Inbox contains only safe summaries. Open the selected request, not a
  // stack of unrelated actions, and never start a decision by focusing it.
  if (inbox && target !== null) {
    const approval = approvals.find(
      ({ approvalId }) => String(approvalId) === target,
    );
    return (
      <Dialog
        // A request can ask for a channel's token.
        instant
        open
        onOpenChange={(open) => {
          if (!open) window.history.back();
        }}
      >
        <DialogContent
          {...(approval && { "aria-describedby": undefined })}
          onOpenAutoFocus={(event) => {
            const panel = event.currentTarget;
            const card =
              panel instanceof HTMLElement
                ? panel.querySelector("article")
                : null;
            if (card) {
              event.preventDefault();
              card.focus();
            }
          }}
        >
          <DialogHeader>
            <DialogTitle>Channel approvals</DialogTitle>
            {approval === undefined && (
              <DialogDescription>
                This request is no longer waiting for approval.
              </DialogDescription>
            )}
          </DialogHeader>
          {approval && (
            <ApprovalCard approval={approval} engine={engine} channelRequest />
          )}
        </DialogContent>
      </Dialog>
    );
  }
  if (approvals.length === 0 || inbox) return null;

  return (
    <aside
      id={CHANNEL_APPROVALS_ID}
      // Takes the focus when a notification opens it.
      tabIndex={-1}
      aria-label="Channel approvals"
      className="
        absolute inset-x-3 bottom-3 z-overlay ml-auto max-h-4/5 max-w-full
        overflow-y-auto rounded-xl border border-border bg-background p-2
        shadow-md
        focus-visible:outline-2 focus-visible:outline-ring
        md:max-w-1/3
      "
    >
      <h2 className="px-2 py-1 text-sm font-semibold">Channel approvals</h2>
      <div className="flex flex-col gap-2">
        {approvals.map((approval) => {
          const { key, approvalId, decision } = approval;
          const flow =
            decision === null ? null : approvedFlow(engine.key, approvalId);
          return (
            <div key={key} className="flex min-w-0 flex-col gap-2">
              <ApprovalCard
                approval={approval}
                engine={engine}
                channelRequest
              />
              {flow === null ? null : (
                <CloseButton
                  flow={flow}
                  onClose={() => {
                    setClosed(new Set([...closed, approvalId]));
                  }}
                />
              )}
            </div>
          );
        })}
      </div>
    </aside>
  );
}
