import { useEffect, useState } from "react";

import { useT } from "../../i18n";
import { Button } from "../../ui";
import { MessageTime } from "./MessageFoot";

/** How long a message may wait for the engine before it says so. */
const LATE_MS = 1000;

/**
 * The state of a message on its way: its time, and after a while in place of
 * it that it is still being sent. Just as tall, so nothing moves once it is
 * confirmed.
 */
export function Sending({ since }: { readonly since: number }) {
  const t = useT();
  // Which one is late: a retry starts over.
  const [late, setLate] = useState(() =>
    Date.now() - since < LATE_MS ? null : since,
  );
  useEffect(() => {
    const timer = window.setTimeout(
      () => {
        setLate(since);
      },
      since + LATE_MS - Date.now(),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [since]);
  return late === since ? (
    <span className="px-2 text-xs text-muted-foreground">
      {t("chat.send.sending")}
    </span>
  ) : (
    <>
      <span className="sr-only">{t("chat.send.sending")}</span>
      <MessageTime time={since} mine />
    </>
  );
}

/**
 * The state of a message that was not sent, as far as is known, with the way
 * to send it again, never taken without the user. The others are in its bar
 * and menu.
 */
export function NotSent({
  problem,
  online,
  onRetry,
}: {
  /** Why, which SendProblem shows below; told here, all at once. */
  readonly problem: string | null;
  readonly online: boolean;
  readonly onRetry: () => void;
}) {
  const t = useT();
  return (
    // Last, so the bar opens beside it and never moves Retry off the pointer.
    <span
      className="
        order-last flex items-center px-2 text-xs whitespace-nowrap
        text-muted-foreground
      "
    >
      <span role="alert" className="text-destructive">
        {t("chat.send.failed")}
        {problem === null ? null : <span className="sr-only">. {problem}</span>}
      </span>{" "}
      <span aria-hidden="true" className="pl-1">
        ·
      </span>{" "}
      {/* In a line no taller than text; for a mouse it clears the bubble. */}
      <Button
        variant="ghost"
        size="sm"
        disabled={!online}
        onClick={onRetry}
        className="
          -my-1 -mr-1 px-1 font-semibold text-foreground
          hover:bg-secondary
          active:bg-accent
          pointer-coarse:-my-4
          pointer-fine:short-control
        "
      >
        {t("chat.send.retry")}
      </Button>
    </span>
  );
}

/** Why it was not sent, below that. */
export function SendProblem({ text }: { readonly text: string }) {
  return (
    <p
      aria-hidden="true"
      className="
        max-w-full px-2 text-right text-xs wrap-anywhere text-muted-foreground
      "
    >
      {text}
    </p>
  );
}
