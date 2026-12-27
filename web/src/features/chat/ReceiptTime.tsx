const clock = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});

const originalStamp = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/** Local arrival time for live messages, original date and time for imports. */
export function ReceiptTime({
  time,
  original = false,
}: {
  readonly time: number;
  readonly original?: boolean;
}) {
  return (
    <span className="relative px-2 text-xs text-muted-foreground">
      <span className="sr-only">{original ? "Sent " : "Received "}</span>
      <time dateTime={new Date(time).toISOString()}>
        {(original ? originalStamp : clock).format(time)}
      </time>
    </span>
  );
}
