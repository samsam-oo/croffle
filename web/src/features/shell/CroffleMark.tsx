import { cn } from "../../ui";

/** Decorative: the wordmark or page names the app. */
export function CroffleMark({
  size = "md",
}: {
  /** `sm` 24px, for beside the wordmark; `md` 32px; `lg` 48px. */
  readonly size?: "sm" | "md" | "lg";
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "croffle-mark",
        size === "sm" && "size-6",
        size === "md" && "h-8 w-8",
        size === "lg" && "h-12 w-12",
      )}
    />
  );
}
