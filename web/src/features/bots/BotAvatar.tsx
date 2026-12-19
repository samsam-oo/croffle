import { cn } from "../../ui";

/** First character of the bot name, upper-cased; names are never empty. */
function monogram(name: string): string {
  const [first = "?"] = Array.from(name.trim());
  return first.toLocaleUpperCase();
}

/**
 * Decorative round monogram for a bot, an ink tint that reads on every
 * surface, or solid ink when `inverted` (the selected roster row); the bot
 * name is always rendered as text next to it.
 */
export function BotAvatar({
  name,
  size = "md",
  inverted = false,
}: {
  readonly name: string;
  readonly size?: "md" | "lg";
  readonly inverted?: boolean;
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        `
          flex shrink-0 items-center justify-center rounded-full font-medium
          select-none
        `,
        size === "md" ? "h-8 w-8 text-sm" : "h-10 w-10 text-base",
        inverted
          ? "bg-primary text-primary-foreground"
          : "bg-foreground/10 text-foreground",
      )}
    >
      {monogram(name)}
    </span>
  );
}
