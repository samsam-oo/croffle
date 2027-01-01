import { ShieldAlert, ShieldCheck, ShieldX, TriangleAlert } from "lucide-react";
import { useId, type ReactNode, type Ref } from "react";

import { useT } from "../../i18n";
import { cn } from "../../ui";
import type { Engine } from "../connection";
import { PlainText } from "./PlainText";

/** What an approval needs of the engine, which its log's events leave as is. */
export type ApprovalEngine = Pick<
  Engine,
  | "status"
  | "deviceId"
  | "key"
  | "bots"
  | "nodes"
  | "devices"
  | "tree"
  | "decide"
  | "refresh"
> & {
  /** What each AI account is called, by its ID, where that is known. */
  readonly accounts?: ReadonlyMap<number, string>;
  /** The chat is archived: its requests show, but none is decided there. */
  readonly readOnly?: boolean;
};

/**
 * Where an approval stands: `waiting` for this user, `quiet` with nothing to
 * decide here, `approved`, `refused`, or `expired`.
 */
export type ApprovalTone =
  "waiting" | "quiet" | "approved" | "refused" | "expired";

function ToneIcon({ tone }: { readonly tone: ApprovalTone }) {
  switch (tone) {
    case "waiting":
    case "quiet":
      return (
        <ShieldAlert
          aria-hidden="true"
          className={cn(
            "size-5 shrink-0",
            tone === "quiet" ? "text-muted-foreground" : "text-warning",
          )}
        />
      );
    case "approved":
      return (
        <ShieldCheck
          aria-hidden="true"
          className="size-5 shrink-0 text-success"
        />
      );
    case "refused":
    case "expired":
      return (
        <ShieldX
          aria-hidden="true"
          className={cn(
            "size-5 shrink-0",
            tone === "expired" ? "text-muted-foreground" : "text-destructive",
          )}
        />
      );
  }
}

/** The card around any approval: its state, what it is for, and the rest. */
export function ApprovalFrame({
  ref,
  title,
  task,
  tone,
  icon,
  action,
  summary,
  children,
  footer,
}: {
  /** Takes the focus when its buttons go away. */
  readonly ref: Ref<HTMLElement>;
  readonly title: ReactNode;
  /** A resolved request's task, shown before its compact state. */
  readonly task?: ReactNode;
  readonly tone: ApprovalTone;
  /** What it is about, in place of the shield that tells its state. */
  readonly icon?: ReactNode;
  /** A quiet button at the end of the title's line, no taller than it. */
  readonly action?: ReactNode;
  readonly summary: ReactNode;
  readonly children: ReactNode;
  readonly footer?: ReactNode;
}) {
  const titleId = useId();
  const taskId = useId();
  return (
    <article
      ref={ref}
      tabIndex={-1}
      aria-labelledby={task === undefined ? titleId : `${taskId} ${titleId}`}
      className={cn(
        `
          flex min-w-0 flex-col gap-3 rounded-xl px-4 py-3 select-text
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        `,
        // Waiting for a decision, the card stands a step above the thread.
        tone === "waiting" ? "bg-surface-raised" : "bg-surface",
        task !== undefined && "gap-1",
      )}
    >
      <header
        className={cn(
          "flex gap-3",
          task === undefined && action === undefined
            ? "items-start"
            : "items-center",
        )}
      >
        {icon ?? <ToneIcon tone={tone} />}
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          {task === undefined ? (
            <h3
              id={titleId}
              className="text-base font-semibold wrap-anywhere text-foreground"
            >
              {title}
            </h3>
          ) : (
            <div className="flex min-w-0 items-center gap-x-2">
              <h3
                id={taskId}
                className="
                  min-w-0 text-base font-semibold wrap-anywhere text-foreground
                "
              >
                {task}
              </h3>
              <span
                id={titleId}
                className={cn(
                  "ml-auto shrink-0 text-xs font-medium",
                  tone === "approved" && "text-success",
                  tone === "refused" && "text-destructive",
                  tone === "waiting" && "text-warning",
                  (tone === "quiet" || tone === "expired") &&
                    "text-muted-foreground",
                )}
              >
                {title}
              </span>
            </div>
          )}
          {summary}
        </div>
        {action}
      </header>
      {task === undefined ? (
        children
      ) : (
        <div className="ml-8 flex min-w-0 flex-col gap-1">{children}</div>
      )}
      {footer}
    </article>
  );
}

/**
 * What is approved, character by character, hidden ones shown. `compact`, for
 * a row of a list, scrolls a long one in itself rather than cutting it.
 */
export function ExactText({
  compact = false,
  children,
}: {
  readonly compact?: boolean;
  readonly children: string;
}) {
  const t = useT();
  return (
    <pre
      // Focusable, so that the arrow keys scroll it too.
      {...(compact && {
        tabIndex: 0,
        role: "region",
        "aria-label": t("chatAsking.approval.exact"),
      })}
      className={cn(
        `
          rounded-lg bg-surface-sunken px-3 py-2 font-mono wrap-break-word
          whitespace-pre-wrap text-foreground
        `,
        compact
          ? `
            exact-request overflow-y-auto text-xs
            focus-visible:outline-2 focus-visible:outline-offset-2
            focus-visible:outline-ring
          `
          : "text-sm",
      )}
    >
      <PlainText text={children} strict />
    </pre>
  );
}

/** One thing to know before approving. */
export function Caution({ children }: { readonly children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 text-sm text-warning">
      <TriangleAlert aria-hidden="true" className="size-4 shrink-0" />
      <span className="min-w-0 wrap-break-word">{children}</span>
    </p>
  );
}

function HiddenCharacters() {
  return useT()("chatAsking.approval.hidden");
}

/** For a `Caution`: the text shows hidden characters as codes. */
export const HIDDEN_CHARACTERS = <HiddenCharacters />;
