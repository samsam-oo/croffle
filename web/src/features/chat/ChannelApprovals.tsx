import { useMemo, useState, useSyncExternalStore } from "react";

import { useT } from "../../i18n";
import type { Engine } from "../connection";
import type { Item as InboxItem } from "../inbox/api";
import {
  CHANNEL_APPROVALS_ID,
  navigate,
  viewerPage,
} from "../shell/navigation";
import {
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "../../ui";
import { ApprovalCard } from "./ApprovalCard";
import { AskCard } from "./asking/AskCard";
import { SubmitError } from "./asking/SubmitError";
import type { AskRequest } from "./asking/types";
import type { AskingView } from "./asking/useAsking";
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
  const t = useT();
  const { step, follow } = useSyncExternalStore(flow.subscribe, flow.snapshot);
  const busy =
    step === "sending" ||
    step === "loading" ||
    follow?.state === "waiting" ||
    follow?.state === "verifying";
  return busy ? null : (
    <Button variant="outline" size="sm" className="self-end" onClick={onClose}>
      {t("chatAsking.channel.close")}
    </Button>
  );
}

/** A question of a hidden chat. Its card holds what the user entered. */
function ChannelQuestion({
  request,
  engine,
  asking,
}: {
  readonly request: AskRequest;
  readonly engine: Engine;
  readonly asking: AskingView;
}) {
  const t = useT();
  const bot = engine.bots.find(({ id }) => String(id) === request.bot_id);
  return (
    <AskCard
      request={request}
      botName={bot?.name ?? t("chatAsking.channel.unknownBot")}
      deviceKey={engine.key}
      onSubmit={async (submission) => {
        if (engine.status !== "online") {
          throw new SubmitError("chatAsking.channel.offline");
        }
        await asking.submit(submission);
      }}
      onOpenBrowser={() => {
        // The browser is the bot's, not the chat's: its own chat shows it.
        if (bot === undefined) return;
        const page = viewerPage(
          bot.sessionId,
          { nodeId: null, botId: bot.id },
          bot.id,
        );
        navigate("chat", page);
      }}
    />
  );
}

/** Questions the log tells of whose list could not be loaded. */
function MissedQuestions({ asking }: { readonly asking: AskingView }) {
  const t = useT();
  return (
    <div className="flex flex-wrap items-center gap-2 px-2 py-1">
      <p role="alert" className="text-sm text-destructive">
        {t("chatAsking.channel.loadFailed")}
      </p>
      <Button
        variant="outline"
        size="sm"
        aria-label={t("chatAsking.channel.retryLabel")}
        onClick={() => {
          void asking.reload();
        }}
      >
        {t("chatAsking.retry")}
      </Button>
    </div>
  );
}

/**
 * Pending approvals and questions of channel sessions, delivered without
 * their hidden sessions. A change of croffle that this page approved stays
 * until it is closed: only here is its sign-in link, or why it failed.
 */
export function ChannelApprovals({
  engine,
  asking,
  inbox = false,
  opened = null,
}: {
  readonly engine: Engine;
  readonly asking: AskingView;
  readonly inbox?: boolean;
  /** What the Inbox was asked to show. */
  readonly opened?: Pick<InboxItem, "kind" | "target"> | null;
}) {
  const t = useT();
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
  const questions = asking.requests.filter(
    ({ session_id: session }) => session === "0",
  );
  const missed = asking.missed.has(0n);
  // Inbox contains only safe summaries. Open the selected request, not a
  // stack of unrelated actions, and never start a decision by focusing it.
  let dialog = null;
  if (inbox && (opened?.kind === "approval" || opened?.kind === "question")) {
    const { kind, target } = opened;
    const approval =
      kind === "approval"
        ? approvals.find(({ approvalId }) => String(approvalId) === target)
        : undefined;
    const question =
      kind === "question"
        ? questions.find(({ request_id: id }) => id === target)
        : undefined;
    const unloaded = kind === "question" && question === undefined && missed;
    const shown = approval !== undefined || question !== undefined || unloaded;
    dialog = (
      <Dialog
        // A request can ask for a channel's token.
        instant
        open
        onOpenChange={(open) => {
          if (!open) navigate("workspace", "inbox", "replace");
        }}
      >
        <DialogContent
          {...(shown && { "aria-describedby": undefined })}
          size="drawer"
          dismiss="buttons"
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
            <DialogTitle>{t("chatAsking.channel.title")}</DialogTitle>
          </DialogHeader>
          <DialogBody>
            {!shown && (
              <DialogDescription>
                {t(
                  kind === "approval"
                    ? "chatAsking.channel.noApproval"
                    : "chatAsking.channel.noQuestion",
                )}
              </DialogDescription>
            )}
            {approval && (
              <ApprovalCard
                approval={approval}
                engine={engine}
                channelRequest
              />
            )}
            {question && (
              <ChannelQuestion
                key={question.request_id}
                request={question}
                engine={engine}
                asking={asking}
              />
            )}
            {unloaded && <MissedQuestions asking={asking} />}
          </DialogBody>
        </DialogContent>
      </Dialog>
    );
  }
  // Only what the user entered in a question stays here behind the Inbox and
  // Settings: neither shows more than the selected request.
  const pending = inbox ? [] : approvals;
  if (pending.length === 0 && questions.length === 0 && (inbox || !missed)) {
    return dialog;
  }

  return (
    <>
      <aside
        hidden={inbox}
        id={CHANNEL_APPROVALS_ID}
        // Takes the focus when a notification opens it.
        tabIndex={-1}
        aria-label={t("chatAsking.channel.title")}
        className="
          absolute inset-x-3 bottom-3 z-overlay ml-auto max-h-4/5 max-w-full
          overflow-y-auto rounded-xl border border-border bg-background p-2
          shadow-md
          focus-visible:outline-2 focus-visible:outline-ring
          md:max-w-1/3
        "
      >
        <h2 className="px-2 py-1 text-sm font-semibold">
          {t("chatAsking.channel.title")}
        </h2>
        <div className="flex flex-col gap-2">
          {pending.map((approval) => {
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
          {questions.map((request) => (
            <ChannelQuestion
              key={request.request_id}
              request={request}
              engine={engine}
              asking={asking}
            />
          ))}
          {missed ? <MissedQuestions asking={asking} /> : null}
        </div>
      </aside>
      {dialog}
    </>
  );
}
