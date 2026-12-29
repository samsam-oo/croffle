import { CircleAlert } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "../../ui";
import { ReceiptTime } from "./ReceiptTime";

/** How long a message may wait for the engine before it says so. */
const LATE_MS = 1000;

/**
 * Under a message on its way, in place of its time and just as tall, so
 * nothing moves once it is confirmed: that time, and after a while that it is
 * still being sent.
 */
export function Sending({
  since,
  timed = true,
}: {
  readonly since: number;
  /** Off where messages show no time: until it is late, nothing shows. */
  readonly timed?: boolean;
}) {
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
    <span className="relative px-2 text-xs text-muted-foreground">
      Sending…
    </span>
  ) : timed ? (
    <ReceiptTime time={since} label="Sending, " />
  ) : (
    <span className="sr-only">Sending</span>
  );
}

/**
 * Under a message that was not sent, as far as is known: why, and the ways
 * out, none of which is ever taken without the user.
 */
export function NotSent({
  problem,
  online,
  onRetry,
  onEdit,
  onDiscard,
}: {
  readonly problem: string | null;
  readonly online: boolean;
  readonly onRetry: () => void;
  readonly onEdit: () => void;
  readonly onDiscard: () => void;
}) {
  return (
    <div className="flex max-w-full flex-wrap items-center justify-end gap-x-1">
      <p
        role="alert"
        className="
          flex min-w-0 items-center gap-1 px-2 text-xs wrap-anywhere
          text-destructive
        "
      >
        <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
        {problem === null ? "Not sent." : `Not sent. ${problem}`}
      </p>
      <span className="flex">
        <Button variant="ghost" size="sm" disabled={!online} onClick={onRetry}>
          Retry
        </Button>
        <Button
          variant="ghost"
          size="sm"
          aria-label="Edit in the message field"
          onClick={onEdit}
        >
          Edit
        </Button>
        <Button variant="ghost" size="sm" onClick={onDiscard}>
          Discard
        </Button>
      </span>
    </div>
  );
}
