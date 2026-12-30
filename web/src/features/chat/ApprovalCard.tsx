import { Image as ImageIcon } from "lucide-react";
import { useRef } from "react";

import { t, useLocale, useT } from "../../i18n";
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
import { ofImages, pictureSources } from "./pictures";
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
import { useDecision } from "./useDecision";

type Approval = Extract<Item, { type: "approval" }>;

/**
 * Where an action runs: its node by name, else any that may run it, or for
 * the browser the default one, which is on no node.
 */
function placeOf(action: Action, nodes: readonly NodeInfo[]): string {
  if (onDefaultBrowser(action)) {
    return t("chatAsking.approval.place.browser");
  }
  if (action.node === null) {
    return t("chatAsking.approval.place.any");
  }
  const label = displayLabels(nodes, nodeLabel).get(Number(action.node));
  return label === undefined
    ? t("chatAsking.approval.place.unknown")
    : t("chatAsking.approval.place.node", { node: label });
}

/** What the action does and where, in words, or null for unknown text. */
export function actionWords(
  text: string,
  nodes: readonly NodeInfo[],
): { readonly label: string; readonly where: string } | null {
  const job = parseJobStart(text);
  const action = job ?? parseCall(text);
  if (action) {
    const hours = job?.hours ?? null;
    const place = placeOf(action, nodes);
    return {
      label:
        job === null ? actionLabels[action.verb] : t("chatAsking.approval.job"),
      where:
        hours === null
          ? place
          : t("chatAsking.approval.place.limited", { place, count: hours }),
    };
  }
  const write =
    parseConnectionWrite(text) ??
    pictureSources(text, (id) => displayLabels(nodes, nodeLabel).get(id));
  if (write !== null) return write;
  const channel = parseChannelCommand(text);
  return channel
    ? {
        label: channelLabels[channel.verb],
        where: t("chatAsking.approval.place.room", {
          platform: platformNames[channel.platform],
        }),
      }
    : null;
}

function ActionSummary({
  text,
  nodes,
}: {
  readonly text: string;
  readonly nodes: readonly NodeInfo[];
}) {
  // `actionWords` is in the language of the app.
  useLocale();
  const words = actionWords(text, nodes);
  return words === null ? null : (
    <p className="text-sm wrap-anywhere text-muted-foreground">
      <span className="font-medium text-foreground">{words.label}</span>{" "}
      <PlainText text={words.where} strict />
    </p>
  );
}

/** The action awaiting a decision, exactly as it will run, hidden characters shown. */
export function ActionDetails({
  text,
  compact = false,
}: {
  readonly text: string;
  /** For a row of a list. */
  readonly compact?: boolean;
}) {
  const t = useT();
  const job = parseJobStart(text);
  const action = job ?? parseCall(text);
  // JSON spells control characters out; the command shows them itself.
  const hidden = reveal(job?.target ?? text, true).some(
    (segment) => segment.hidden,
  );
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <ExactText compact={compact}>{action ? action.target : text}</ExactText>
      {action === null || action.contents === null ? null : (
        <>
          <p className="text-xs text-muted-foreground">
            {t("chatAsking.approval.contents")}
          </p>
          {action.contents === "" ? (
            <p
              className="
                rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
                text-muted-foreground
              "
            >
              {t("chatAsking.approval.emptyFile")}
            </p>
          ) : (
            <ExactText compact={compact}>{action.contents}</ExactText>
          )}
        </>
      )}
      {hidden ? <Caution>{HIDDEN_CHARACTERS}</Caution> : null}
    </div>
  );
}

/** The screenshot the AI got from the action, loaded only while it is open. */
function ActionShot({ shot }: { readonly shot: Shot }) {
  const t = useT();
  const title = t("chatAsking.approval.shot", { title: shot.title });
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
  const t = useT();
  const card = useRef<HTMLElement>(null);
  const { sent, disabled, decide } = useDecision(engine, approval.approvalId);
  const { decision, outcome } = approval;
  const connection =
    parseConnectionWrite(approval.action) !== null || ofImages(approval.action);
  const defaultBrowser = onDefaultBrowser(parseCall(approval.action));
  const title = t(
    decision
      ? decision.approve
        ? "chatAsking.approval.approved"
        : decision.expired
          ? "chatAsking.approval.expired"
          : "chatAsking.approval.denied"
      : clipped
        ? "chatAsking.approval.requested"
        : "chatAsking.approval.needed",
  );
  const requester = actorName(approval.requestedBy, engine);
  const requested = channelRequest
    ? t("chatAsking.approval.requestedByChannel")
    : t(
        approval.byBot
          ? "chatAsking.approval.requestedByBot"
          : "chatAsking.approval.requestedBy",
        { actor: requester },
      );
  const answer = (approve: boolean) => {
    decide(approve);
    card.current?.focus();
  };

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
            {t("chatAsking.approval.newer")}
          </p>
          <p className="text-xs text-muted-foreground">{requested}</p>
        </div>
      ) : decision === null ? (
        <div className="flex flex-wrap items-center gap-2">
          <p className="mr-auto min-w-0 text-xs text-muted-foreground">
            {sent ? t("chatAsking.approval.sent") : requested}
          </p>
          {/* The pair wraps as one, so Deny and Approve stay side by side. */}
          <div className="ml-auto flex shrink-0 gap-2">
            <Button
              variant="outline"
              disabled={disabled}
              onClick={() => {
                answer(false);
              }}
            >
              {t("chatAsking.approval.deny")}
            </Button>
            <Button
              disabled={disabled}
              onClick={() => {
                answer(true);
              }}
            >
              {t("chatAsking.approval.approve")}
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-col gap-0.5">
          <p className="text-sm text-muted-foreground">
            {decision.expired
              ? t("chatAsking.approval.ended")
              : t(
                  decision.approve
                    ? "chatAsking.approval.approvedBy"
                    : "chatAsking.approval.deniedBy",
                  { actor: actorName(decision.actorId, engine) },
                )}
            {decision.approve && !outcome && !clipped
              ? ` · ${t(
                  connection || parseChannelCommand(approval.action)
                    ? "chatAsking.approval.sending"
                    : "chatAsking.approval.running",
                )}`
              : null}
          </p>
          <p className="text-xs text-muted-foreground">{requested}</p>
        </div>
      )}

      {outcome ? (
        <Outcome
          outcome={outcome}
          actor={actorName(outcome.actorId, engine)}
          connection={connection ? approval.action : undefined}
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
