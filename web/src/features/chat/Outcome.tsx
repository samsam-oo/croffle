import { CircleAlert, CircleCheck, SquareTerminal } from "lucide-react";
import type { ReactNode } from "react";

import { PlainText } from "./PlainText";
import { browserErrorMessage, errorMessage } from "./text";
import type { Outcome as OutcomeData } from "./timeline";
import { agentErrorMessage } from "./tool";

/** What the engine reports after delivering `/say` or `/react`. */
const channelResults: Readonly<Record<string, string>> = {
  sent: "Sent to the linked room",
  reacted: "Reaction added in the linked room",
};

/** Why an action failed. */
export function ErrorLine({ children }: { readonly children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 text-sm text-destructive">
      <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
      <span className="min-w-0 wrap-break-word">
        <span className="font-medium">Error</span> · {children}
      </span>
    </p>
  );
}

/** Node output shown verbatim, a channel delivery, or an engine error as actionable copy. */
export function Outcome({
  outcome,
  actor,
  connection = false,
  defaultBrowser = false,
  mcpFailure = false,
}: {
  readonly outcome: OutcomeData;
  /** Who the action ran for, already named; without it, no one is. */
  readonly actor?: string;
  /** It answers a write through a connection in Settings. */
  readonly connection?: boolean;
  /** It answers an action in the default browser, which is on no node. */
  readonly defaultBrowser?: boolean;
  /** It tells that the MCP tool called ran and failed. */
  readonly mcpFailure?: boolean;
}) {
  if (mcpFailure) {
    return <ErrorLine>The MCP tool reported a failure.</ErrorLine>;
  }
  if (outcome.kind === "error") {
    return (
      <ErrorLine>
        {connection
          ? agentErrorMessage(outcome.text)
          : defaultBrowser
            ? browserErrorMessage(outcome.text)
            : errorMessage(outcome.text, outcome.channel)}
      </ErrorLine>
    );
  }
  const recipient = actor === undefined ? null : ` · for ${actor}`;
  const delivered = connection
    ? "Sent"
    : outcome.channel
      ? channelResults[outcome.text]
      : undefined;
  if (delivered !== undefined) {
    return (
      <p className="flex items-start gap-2 text-sm text-muted-foreground">
        <CircleCheck aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium text-foreground">{delivered}</span>
          {recipient}
        </span>
      </p>
    );
  }
  return (
    <div className="flex max-w-full min-w-0 flex-col gap-1">
      <span className="flex items-center gap-1 text-xs text-muted-foreground">
        <SquareTerminal aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium text-foreground">Output</span>
          {recipient}
        </span>
      </span>
      <pre
        className="
          rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
          wrap-break-word whitespace-pre-wrap text-foreground
        "
      >
        {outcome.text === "" ? (
          <span className="text-muted-foreground">No output</span>
        ) : (
          <PlainText text={outcome.text} />
        )}
      </pre>
    </div>
  );
}
