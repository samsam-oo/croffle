const date = new Intl.DateTimeFormat(undefined, { dateStyle: "full" });

/** `YYYY-MM-DD` of the local day of `time`, for a `<time>` element. */
function localDate(time: number): string {
  const day = new Date(time);
  const pad = (value: number, width: number) =>
    String(value).padStart(width, "0");
  return `${pad(day.getFullYear(), 4)}-${pad(day.getMonth() + 1, 2)}-${pad(day.getDate(), 2)}`;
}

/**
 * The date above the first entry of a new local day: a quiet tone, no line,
 * centered in the log.
 */
export function DayDivider({ time }: { readonly time: number }) {
  return (
    <li
      className="
        mt-6 flex justify-center
        lg:mt-4
      "
    >
      <time
        dateTime={localDate(time)}
        className="
          rounded-full bg-muted px-3 py-0.5 text-center text-xs
          text-muted-foreground
        "
      >
        {date.format(time)}
      </time>
    </li>
  );
}
