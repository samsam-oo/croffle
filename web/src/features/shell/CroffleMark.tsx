import croffle from "../../croffle.svg";
import { cn } from "../../ui";

/** Decorative: the wordmark or page names the app. */
export function CroffleMark({
  size = "md",
}: {
  /** `sm` 24px, for beside the wordmark; `md` 32px; `lg` 48px. */
  readonly size?: "sm" | "md" | "lg";
}) {
  return (
    <img
      src={croffle}
      alt=""
      aria-hidden="true"
      draggable={false}
      className={cn(
        "shrink-0",
        size === "sm" && "size-6",
        size === "md" && "h-8 w-8",
        size === "lg" && "h-12 w-12",
      )}
    />
  );
}
