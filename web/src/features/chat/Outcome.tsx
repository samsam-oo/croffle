import { CircleAlert, CircleCheck, SquareTerminal } from "lucide-react";
import type { ReactNode } from "react";

import { t, type PlainKey } from "../../i18n";
import { cn } from "../../ui";
import { DRAW } from "./pictures";
import { PlainText } from "./PlainText";
import { browserErrorMessage, errorMessage } from "./text";
import type { Outcome as OutcomeData } from "./timeline";
import { agentErrorMessage } from "./tool";

/** What the engine reports after delivering `/say` or `/react`. */
const channelResults: Readonly<Record<string, PlainKey>> = {
  sent: "chatTools.outcome.roomSent",
  reacted: "chatTools.outcome.roomReacted",
};

/** Why an action failed. */
export function ErrorLine({ children }: { readonly children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 text-sm text-destructive select-text">
      <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
      <span className="min-w-0 wrap-break-word">
        <span className="font-medium">{t("chatTools.outcome.error")}</span> ·{" "}
        {children}
      </span>
    </p>
  );
}

/** Node output shown verbatim, a channel delivery, or an engine error as actionable copy. */
export function Outcome({
  outcome,
  actor,
  connection,
  defaultBrowser = false,
  mcpFailure = false,
  heading = true,
}: {
  readonly outcome: OutcomeData;
  /** Who the action ran for, already named; without it, no one is. */
  readonly actor?: string;
  /**
   * The action it answers, as approved, when that was a write through a
   * connection in Settings or one of `/images`.
   */
  readonly connection?: string | undefined;
  /** It answers an action in the default browser, which is on no node. */
  readonly defaultBrowser?: boolean;
  /** It tells that the MCP tool called ran and failed. */
  readonly mcpFailure?: boolean;
  /** Whether output is named as that for the eye too. */
  readonly heading?: boolean;
}) {
  if (mcpFailure) {
    return <ErrorLine>{t("chatTools.outcome.mcpFailed")}</ErrorLine>;
  }
  if (outcome.kind === "error") {
    return (
      <ErrorLine>
        {connection !== undefined
          ? agentErrorMessage(outcome.text, connection)
          : defaultBrowser
            ? browserErrorMessage(outcome.text)
            : errorMessage(outcome.text, outcome.channel)}
      </ErrorLine>
    );
  }
  const recipient =
    actor === undefined ? null : ` · ${t("chatTools.outcome.for", { actor })}`;
  const delivered =
    connection !== undefined
      ? connection.startsWith(DRAW)
        ? "chat.picture.loaded"
        : "chatTools.outcome.sent"
      : outcome.channel
        ? channelResults[outcome.text]
        : undefined;
  if (delivered !== undefined) {
    return (
      <p className="flex items-start gap-2 text-sm text-muted-foreground">
        <CircleCheck aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium text-foreground">{t(delivered)}</span>
          {recipient}
        </span>
      </p>
    );
  }
  return (
    <div className="flex max-w-full min-w-0 flex-col gap-1">
      <span
        className={cn(
          "flex items-center gap-1 text-xs text-muted-foreground",
          !heading && "sr-only",
        )}
      >
        <SquareTerminal aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium text-foreground">
            {t("chatTools.outcome.output")}
          </span>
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
          <span className="text-muted-foreground">
            {t("chatTools.outcome.empty")}
          </span>
        ) : (
          <PlainText text={outcome.text} />
        )}
      </pre>
    </div>
  );
}
