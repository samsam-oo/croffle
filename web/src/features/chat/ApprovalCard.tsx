import { ShieldAlert, ShieldCheck, ShieldX, TriangleAlert } from "lucide-react";
import { useId, useRef, useState } from "react";

import type { Engine } from "../connection";
import { Button, cn } from "../../ui";
import { actorName } from "./actors";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import {
  actionLabels,
  channelLabels,
  parseAction,
  parseChannelCommand,
  platformNames,
  reveal,
} from "./text";
import type { Item } from "./timeline";

type Approval = Extract<Item, { type: "approval" }>;

/** The action awaiting a decision, exactly as it will run, hidden characters shown. */
function ActionDetails({ text }: { readonly text: string }) {
  const action = parseAction(text);
  const channel = action ? null : parseChannelCommand(text);
  const hidden = reveal(text, true).some((segment) => segment.hidden);
  return (
    <div className="flex min-w-0 flex-col gap-2">
      {channel ? (
        <p className="text-sm text-muted-foreground">
          <span className="font-medium text-foreground">
            {channelLabels[channel.verb]}
          </span>{" "}
          to the {platformNames[channel.platform]} room linked when this was
          requested
        </p>
      ) : null}
      {action ? (
        <p className="text-sm text-muted-foreground">
          <span className="font-medium text-foreground">
            {actionLabels[action.verb]}
          </span>{" "}
          {action.node === null
            ? "on any online node with the scope"
            : `on node ${action.node}`}
        </p>
      ) : null}
      <pre
        className="
          rounded-md border border-border bg-muted px-3 py-2 font-mono text-sm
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
              rounded-md border border-border bg-muted px-3 py-2 font-mono
              text-sm wrap-break-word whitespace-pre-wrap text-foreground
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
 * A risky node action and its lifecycle: who asked, the action itself, the
 * decision and who made it, then the outcome. Any paired device may decide;
 * the first decision wins.
 */
export function ApprovalCard({
  approval,
  engine,
}: {
  readonly approval: Approval;
  readonly engine: Engine;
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
  const title = decision
    ? decision.approve
      ? "Approved"
      : decision.expired
        ? "Expired"
        : "Denied"
    : "Approval needed";
  const requester = actorName(approval.requestedBy, engine);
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
          flex min-w-0 flex-col gap-3 rounded-lg border bg-card p-4 shadow-sm
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        `,
        decision ? "border-border" : "border-warning/50",
      )}
    >
      <header className="flex items-start gap-2">
        {decision === null ? (
          <ShieldAlert
            aria-hidden="true"
            className="size-5 shrink-0 text-warning"
          />
        ) : decision.approve ? (
          <ShieldCheck
            aria-hidden="true"
            className="size-5 shrink-0 text-success"
          />
        ) : (
          <ShieldX
            aria-hidden="true"
            className="size-5 shrink-0 text-destructive"
          />
        )}
        <div className="flex min-w-0 flex-col">
          <h3 id={titleId} className="text-base font-semibold text-foreground">
            {title}
          </h3>
          <p className="text-xs text-muted-foreground">
            {approval.byBot
              ? `Requested by the bot for ${requester}`
              : `Requested by ${requester}`}{" "}
            · approval {approval.approvalId.toString()}
          </p>
        </div>
      </header>

      <ActionDetails text={approval.action} />

      {decision?.expired === true ? (
        <p className="text-sm text-muted-foreground">
          Expired because the reply that asked for it ended
        </p>
      ) : decision ? (
        <p className="text-sm text-muted-foreground">
          {title} by {actorName(decision.actorId, engine)}
          {decision.approve && !outcome
            ? parseChannelCommand(approval.action)
              ? " · sending"
              : " · running on a node"
            : null}
        </p>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <p className="mr-auto text-xs text-muted-foreground">
            {sent
              ? "Decision sent. Waiting for the engine."
              : "Any paired device can decide. The first decision counts."}
          </p>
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
      )}

      {outcome ? (
        <Outcome outcome={outcome} actor={actorName(outcome.actorId, engine)} />
      ) : null}
    </article>
  );
}
