const clock = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});

/**
 * When this device received a message live, in local time. Events carry no
 * time of their own, so only messages that arrived while shown have one.
 */
export function ReceiptTime({ time }: { readonly time: number }) {
  return (
    <span className="relative px-2 text-xs text-muted-foreground">
      <span className="sr-only">Received </span>
      <time dateTime={new Date(time).toISOString()}>{clock.format(time)}</time>
    </span>
  );
}
