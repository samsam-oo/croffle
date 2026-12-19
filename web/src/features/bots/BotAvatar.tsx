import { cn } from "../../ui";

/** First character of the bot name, upper-cased; names are never empty. */
function monogram(name: string): string {
  const [first = "?"] = Array.from(name.trim());
  return first.toLocaleUpperCase();
}

/** Decorative monogram for a bot; the bot name is always rendered as text next to it. */
export function BotAvatar({
  name,
  size = "md",
}: {
  readonly name: string;
  readonly size?: "md" | "lg";
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        `
          flex shrink-0 items-center justify-center rounded-md border
          border-border bg-card font-medium text-foreground
        `,
        size === "md" ? "h-8 w-8 text-sm" : "h-10 w-10 text-base",
      )}
    >
      {monogram(name)}
    </span>
  );
}
