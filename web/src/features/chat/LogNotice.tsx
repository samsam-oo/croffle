import { CircleAlert } from "lucide-react";
import type { ReactNode } from "react";

import { t } from "../../i18n";
import { Button } from "../../ui";

/** Something the log could not show, over its edge, with what to do about it. */
export function LogNotice({
  text,
  children,
}: {
  readonly text: string;
  /** The buttons. */
  readonly children: ReactNode;
}) {
  return (
    <p
      className="
        pointer-events-auto flex items-center gap-2 rounded-full
        bg-surface-raised py-1 pr-1 pl-3 text-sm text-foreground shadow-sm
      "
    >
      <CircleAlert
        aria-hidden="true"
        className="size-4 shrink-0 text-destructive"
      />
      <span role="alert">{text}</span>
      {children}
    </p>
  );
}

const LOAD_FAILED = {
  earlier: {
    text: "chat.log.earlier.failed",
    retry: "chat.log.earlier.retry",
  },
  newer: { text: "chat.log.newer.failed", retry: "chat.log.newer.retry" },
} as const;

/** A page of the log that did not load, with a way to ask again. */
export function LoadFailed({
  what,
  onRetry,
}: {
  readonly what: "earlier" | "newer";
  readonly onRetry: () => void;
}) {
  const { text, retry } = LOAD_FAILED[what];
  return (
    <LogNotice text={t(text)}>
      <Button
        variant="ghost"
        size="sm"
        className="rounded-full"
        aria-label={t(retry)}
        onClick={onRetry}
      >
        {t("chat.retry")}
      </Button>
    </LogNotice>
  );
}
