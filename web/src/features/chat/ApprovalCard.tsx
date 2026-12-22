import { ShieldAlert, ShieldCheck, ShieldX, TriangleAlert } from "lucide-react";
import { useId, useRef, useState } from "react";

import type { Engine, NodeInfo } from "../connection";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { Button, cn } from "../../ui";
import { actorName } from "./actors";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import {
  actionLabels,
  channelLabels,
  parseCall,
  parseChannelCommand,
  parseConnectionWrite,
  platformNames,
  reveal,
} from "./text";
import type { Item } from "./timeline";

type Approval = Extract<Item, { type: "approval" }>;

/** Where a node action runs: its node by name, else any that may run it. */
function placeOf(node: string | null, nodes: readonly NodeInfo[]): string {
  if (node === null) {
    return "on any online node with the scope";
  }
  const label = displayLabels(nodes, nodeLabel).get(Number(node));
  return label === undefined ? "on an unknown node" : `on ${label}`;
}

/** What the action does and where, in words, or null for unknown text. */
function ActionSummary({
  text,
  nodes,
}: {
  readonly text: string;
  readonly nodes: readonly NodeInfo[];
}) {
  const action = parseCall(text);
  if (action) {
    return (
      <p className="text-sm wrap-anywhere text-muted-foreground">
        <span className="font-medium text-foreground">
          {actionLabels[action.verb]}
        </span>{" "}
        <PlainText text={placeOf(action.node, nodes)} strict />
      </p>
    );
  }
  const write = parseConnectionWrite(text);
  if (write !== null) {
    return (
      <p className="text-sm text-muted-foreground">
        <span className="font-medium text-foreground">{write.label}</span>{" "}
        {write.where}
      </p>
    );
  }
  const channel = parseChannelCommand(text);
  return channel ? (
    <p className="text-sm text-muted-foreground">
      <span className="font-medium text-foreground">
        {channelLabels[channel.verb]}
      </span>{" "}
      to the {platformNames[channel.platform]} room linked when this was
      requested
    </p>
  ) : null;
}

/** The action awaiting a decision, exactly as it will run, hidden characters shown. */
function ActionDetails({ text }: { readonly text: string }) {
  const action = parseCall(text);
  const hidden = reveal(text, true).some((segment) => segment.hidden);
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <pre
        className="
          rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
          wrap-break-word whitespace-pre-wrap text-foreground
        "
      >
        <PlainText text={action ? action.target : text} strict />
      </pre>
      {action === null || action.contents === null ? null : (
        <>
          <p className="text-xs text-muted-foreground">Contents</p>
          <pre
            className="
              rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
              wrap-break-word whitespace-pre-wrap text-foreground
            "
          >
            {action.contents === "" ? (
              <span className="text-muted-foreground">Empty file</span>
            ) : (
              <PlainText text={action.contents} strict />
            )}
          </pre>
        </>
      )}
      {hidden ? (
        <p className="flex items-start gap-2 text-sm text-warning">
          <TriangleAlert aria-hidden="true" className="size-4 shrink-0" />
          Contains hidden characters, shown as U+ codes. Check before approving.
        </p>
      ) : null}
    </div>
  );
}

/**
 * A risky node action and its lifecycle: what it does, the exact action, who
 * asked, the decision and who made it, then the outcome. Any paired device
 * may decide; the first decision wins.
 */
export function ApprovalCard({
  approval,
  engine,
  clipped = false,
}: {
  readonly approval: Approval;
  readonly engine: Engine;
  /**
   * Its decision or outcome may lie past the loaded older messages: it
   * offers no decision and shows no progress.
   */
  readonly clipped?: boolean;
}) {
  const titleId = useId();
  const card = useRef<HTMLElement>(null);
  const [sent, setSent] = useState(false);
  const [seenStatus, setSeenStatus] = useState(engine.status);
  // A decision sent before a reconnect may have been lost: allow it again.
  if (seenStatus !== engine.status) {
    setSeenStatus(engine.status);
    setSent(false);
  }

  const { decision, outcome } = approval;
  const connection = parseConnectionWrite(approval.action) !== null;
  const title = decision
    ? decision.approve
      ? "Approved"
      : decision.expired
        ? "Expired"
        : "Denied"
    : clipped
      ? "Approval requested"
      : "Approval needed";
  const requester = actorName(approval.requestedBy, engine);
  const requested = approval.byBot
    ? `Requested by the bot for ${requester}`
    : `Requested by ${requester}`;
  const decide = (approve: boolean) => {
    engine.decide(approval.approvalId, approve);
    setSent(true);
    card.current?.focus();
  };
  const disabled = sent || engine.status !== "online";

  return (
    <article
      ref={card}
      tabIndex={-1}
      aria-labelledby={titleId}
      className={cn(
        `
          flex min-w-0 flex-col gap-3 rounded-xl px-4 py-3
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        `,
        // Waiting for a decision, the card stands a step above the thread.
        decision || clipped ? "bg-surface" : "bg-surface-raised",
      )}
    >
      <header className="flex items-start gap-3">
        {decision === null ? (
          <ShieldAlert
            aria-hidden="true"
            className={cn(
              "size-5 shrink-0",
              clipped ? "text-muted-foreground" : "text-warning",
            )}
          />
        ) : decision.approve ? (
          <ShieldCheck
            aria-hidden="true"
            className="size-5 shrink-0 text-success"
          />
        ) : (
          <ShieldX
            aria-hidden="true"
            className={cn(
              "size-5 shrink-0",
              decision.expired ? "text-muted-foreground" : "text-destructive",
            )}
          />
        )}
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id={titleId} className="text-base font-semibold text-foreground">
            {title}
          </h3>
          <ActionSummary text={approval.action} nodes={engine.nodes} />
        </div>
      </header>

      <ActionDetails text={approval.action} />

      {decision === null && clipped ? (
        <div className="flex flex-col gap-0.5">
          <p className="text-sm text-muted-foreground">
            See newer messages for its decision
          </p>
          <p className="text-xs text-muted-foreground">{requested}</p>
        </div>
      ) : decision === null ? (
        <div className="flex flex-wrap items-center gap-2">
          <p className="mr-auto min-w-0 text-xs text-muted-foreground">
            {sent ? "Decision sent. Waiting for the engine." : requested}
          </p>
          {/* The pair wraps as one, so Deny and Approve stay side by side. */}
          <div className="ml-auto flex shrink-0 gap-2">
            <Button
              variant="outline"
              disabled={disabled}
              onClick={() => {
                decide(false);
              }}
            >
              Deny
            </Button>
            <Button
              disabled={disabled}
              onClick={() => {
                decide(true);
              }}
            >
              Approve
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-col gap-0.5">
          <p className="text-sm text-muted-foreground">
            {decision.expired
              ? "Expired because the reply that asked for it ended"
              : `${title} by ${actorName(decision.actorId, engine)}`}
            {decision.approve && !outcome && !clipped
              ? connection || parseChannelCommand(approval.action)
                ? " · sending"
                : " · running on a node"
              : null}
          </p>
          <p className="text-xs text-muted-foreground">{requested}</p>
        </div>
      )}

      {outcome ? (
        <Outcome
          outcome={outcome}
          actor={actorName(outcome.actorId, engine)}
          connection={connection}
        />
      ) : null}
    </article>
  );
}
