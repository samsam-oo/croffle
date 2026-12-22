import { cn } from "../../ui";

/**
 * The croffle mark: two pairs of ink strands woven over and under like a
 * pressed lattice, turned on the diagonal. Drawn in `currentColor`, so it
 * takes the ink of the text around it; decorative, the wordmark or page
 * names the app.
 */
export function CroffleMark({
  size = "md",
}: {
  /** `sm` 16px, for beside the wordmark; `md` 32px; `lg` 48px. */
  readonly size?: "sm" | "md" | "lg";
}) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 32 32"
      fill="none"
      stroke="currentColor"
      strokeWidth="3.5"
      strokeLinecap="round"
      className={cn(
        "shrink-0 text-foreground",
        size === "sm" && "size-4",
        size === "md" && "h-8 w-8",
        size === "lg" && "h-12 w-12",
      )}
    >
      <path
        transform="rotate(45 16 16)"
        d="M3 11H16.25M25.75 11H29M3 21H6.25M15.75 21H29M11 3V6.25M11 15.75V29M21 3V16.25M21 25.75V29"
      />
    </svg>
  );
}
