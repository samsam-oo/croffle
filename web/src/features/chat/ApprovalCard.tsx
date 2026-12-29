import { Image as ImageIcon } from "lucide-react";
import { useRef, useState } from "react";

import type { NodeInfo } from "../connection";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import type { Shot } from "../screen/shots";
import { Button } from "../../ui";
import { actorName } from "./actors";
import {
  type ApprovalEngine,
  ApprovalFrame,
  Caution,
  ExactText,
  HIDDEN_CHARACTERS,
} from "./ApprovalFrame";
import { Disclosure } from "./Disclosure";
import { manageOp } from "./manage";
import { ManageCard } from "./ManageCard";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import { ShotStrip } from "./ShotStrip";
import {
  type Action,
  actionLabels,
  channelLabels,
  onDefaultBrowser,
  parseCall,
  parseChannelCommand,
  parseConnectionWrite,
  parseJobStart,
  platformNames,
  reveal,
} from "./text";
import type { Item } from "./timeline";
import { mcpFailed } from "./tool";

type Approval = Extract<Item, { type: "approval" }>;

/**
 * Where an action runs: its node by name, else any that may run it, or for
 * the browser the default one, which is on no node.
 */
function placeOf(action: Action, nodes: readonly NodeInfo[]): string {
  if (onDefaultBrowser(action)) {
    return "in the default browser";
  }
  if (action.node === null) {
    return "on any online node with the scope";
  }
  const label = displayLabels(nodes, nodeLabel).get(Number(action.node));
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
  const job = parseJobStart(text);
  const action = job ?? parseCall(text);
  if (action) {
    return (
      <p className="text-sm wrap-anywhere text-muted-foreground">
        <span className="font-medium text-foreground">
          {job === null
            ? actionLabels[action.verb]
            : "Run command in the background"}
        </span>{" "}
        <PlainText text={placeOf(action, nodes)} strict />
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
      to the linked {platformNames[channel.platform]} room
    </p>
  ) : null;
}

/** The action awaiting a decision, exactly as it will run, hidden characters shown. */
function ActionDetails({ text }: { readonly text: string }) {
  const job = parseJobStart(text);
  const action = job ?? parseCall(text);
  // JSON spells control characters out; the command shows them itself.
  const hidden = reveal(job?.target ?? text, true).some(
    (segment) => segment.hidden,
  );
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <ExactText>{action ? action.target : text}</ExactText>
      {action === null || action.contents === null ? null : (
        <>
          <p className="text-xs text-muted-foreground">Contents</p>
          {action.contents === "" ? (
            <p
              className="
                rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
                text-muted-foreground
              "
            >
              Empty file
            </p>
          ) : (
            <ExactText>{action.contents}</ExactText>
          )}
        </>
      )}
      {hidden ? <Caution>{HIDDEN_CHARACTERS}</Caution> : null}
    </div>
  );
}

/** The screenshot the AI got from the action, loaded only while it is open. */
function ActionShot({ shot }: { readonly shot: Shot }) {
  const title = `${shot.title} screenshot`;
  return (
    <Disclosure
      icon={<ImageIcon aria-hidden="true" className="size-4 shrink-0" />}
      title={title}
      summary={
        <span className="min-w-0 truncate font-medium text-foreground">
          {title}
        </span>
      }
    >
      {() => <ShotStrip shot={shot} />}
    </Disclosure>
  );
}

interface Props {
  readonly approval: Approval;
  readonly engine: ApprovalEngine;
  /** The request came from an external chat channel, not this device. */
  readonly channelRequest?: boolean;
  /**
   * Its decision or outcome may lie past the loaded older messages: it
   * offers no decision and shows no progress.
   */
  readonly clipped?: boolean;
  /** The screenshot the AI got from the action, if this page has it. */
  readonly shot?: Shot | undefined;
}

/**
 * What waits for the user's approval, and what came of it. Any paired device
 * may decide; the first decision wins.
 */
export function ApprovalCard(props: Props) {
  const op = manageOp(props.approval.action);
  return op === null ? (
    <ActionCard {...props} />
  ) : (
    <ManageCard
      approval={props.approval}
      op={op}
      engine={props.engine}
      clipped={props.clipped ?? false}
      channelRequest={props.channelRequest ?? false}
    />
  );
}

/**
 * A risky node action and its lifecycle: what it does, the exact action, who
 * asked, the decision and who made it, then the outcome.
 */
function ActionCard({
  approval,
  engine,
  clipped = false,
  shot,
  channelRequest = false,
}: Props) {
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
  const defaultBrowser = onDefaultBrowser(parseCall(approval.action));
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
  const requested = channelRequest
    ? "Requested via a channel"
    : approval.byBot
      ? `Requested by the bot for ${requester}`
      : `Requested by ${requester}`;
  const decide = (approve: boolean) => {
    engine.decide(approval.approvalId, approve);
    setSent(true);
    card.current?.focus();
  };
  const disabled = sent || engine.status !== "online";

  return (
    <ApprovalFrame
      ref={card}
      title={title}
      tone={
        decision === null
          ? clipped
            ? "quiet"
            : "waiting"
          : decision.approve
            ? "approved"
            : decision.expired
              ? "expired"
              : "refused"
      }
      summary={<ActionSummary text={approval.action} nodes={engine.nodes} />}
    >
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
            {sent ? "Decision sent." : requested}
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
              ? "The reply that asked for it ended"
              : `${title} by ${actorName(decision.actorId, engine)}`}
            {decision.approve && !outcome && !clipped
              ? connection || parseChannelCommand(approval.action)
                ? " · sending"
                : " · running"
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
          defaultBrowser={defaultBrowser}
          mcpFailure={
            outcome.kind === "result" &&
            mcpFailed(approval.action, outcome.text)
          }
        />
      ) : null}
      {shot === undefined ? null : <ActionShot shot={shot} />}
    </ApprovalFrame>
  );
}
