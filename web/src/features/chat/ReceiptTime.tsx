const clock = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});

/**
 * When this device received a message live, in local time. Only messages
 * that arrived while shown have one; history shows its dates between days.
 */
export function ReceiptTime({ time }: { readonly time: number }) {
  return (
    <span className="relative px-2 text-xs text-muted-foreground">
      <span className="sr-only">Received </span>
      <time dateTime={new Date(time).toISOString()}>{clock.format(time)}</time>
    </span>
  );
}
