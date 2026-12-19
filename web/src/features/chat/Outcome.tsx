import { CircleAlert, CircleCheck, SquareTerminal } from "lucide-react";

import { PlainText } from "./PlainText";
import { errorMessage } from "./text";
import type { Outcome as OutcomeData } from "./timeline";

/** What the engine reports after delivering `/say` or `/react`. */
const channelResults: Readonly<Record<string, string>> = {
  sent: "Sent to the linked room",
  reacted: "Reaction added in the linked room",
};

/** Node output shown verbatim, a channel delivery, or an engine error as actionable copy. */
export function Outcome({
  outcome,
  actor,
}: {
  readonly outcome: OutcomeData;
  /** Who the action ran for, already named. */
  readonly actor: string;
}) {
  if (outcome.kind === "error") {
    return (
      <p className="flex items-start gap-2 text-sm text-destructive">
        <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium">Error</span> ·{" "}
          {errorMessage(outcome.text, outcome.channel)}
        </span>
      </p>
    );
  }
  const delivered = outcome.channel ? channelResults[outcome.text] : undefined;
  if (delivered !== undefined) {
    return (
      <p className="flex items-start gap-2 text-sm text-muted-foreground">
        <CircleCheck aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium text-foreground">{delivered}</span> · for{" "}
          {actor}
        </span>
      </p>
    );
  }
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <span className="flex items-center gap-1 text-xs text-muted-foreground">
        <SquareTerminal aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium text-foreground">Output</span> · for{" "}
          {actor}
        </span>
      </span>
      <pre
        className="
          rounded-md border border-border bg-muted px-3 py-2 font-mono text-sm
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
