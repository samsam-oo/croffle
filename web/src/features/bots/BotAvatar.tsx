import { cn } from "../../ui";
import type { BotMark, BotState } from "./sample-bots";

const stateDot: Readonly<Record<BotState, string>> = {
  idle: "bg-idle",
  thinking: "bg-thinking",
  working: "bg-working",
  waiting: "bg-waiting",
  blocked: "bg-blocked",
  done: "bg-done",
};

function MarkGlyph({ mark }: { readonly mark: BotMark }) {
  switch (mark) {
    case "scout":
      return (
        <>
          <circle cx="10" cy="10" r="6.5" />
          <path d="m12.6 7.4-1.5 3.7-3.7 1.5 1.5-3.7z" fill="currentColor" />
        </>
      );
    case "quill":
      return (
        <>
          <path d="M4.5 15.5c3-1 8.5-6 11-11" />
          <path d="M8 15.5h7.5" />
        </>
      );
    case "harbor":
      return (
        <>
          <path d="M4.5 14.5V11a5.5 5.5 0 0 1 11 0v3.5" />
          <path d="M3 14.5h14" />
          <path d="M10 5.5V3.5" />
        </>
      );
    case "fern":
      return (
        <>
          <path d="M10 16.5V4" />
          <path d="M10 7.5 6.5 5M10 7.5 13.5 5M10 11 5.5 8.5M10 11l4.5-2.5M10 14.5 6 12.5M10 14.5l4-2" />
        </>
      );
    case "tally":
      return (
        <>
          <rect x="4" y="4" width="5" height="5" rx="1" fill="currentColor" />
          <rect x="11" y="4" width="5" height="5" rx="1" />
          <rect x="4" y="11" width="5" height="5" rx="1" />
          <rect x="11" y="11" width="5" height="5" rx="1" />
        </>
      );
    case "moss":
      return (
        <>
          <circle cx="10" cy="10" r="6.5" />
          <circle cx="10" cy="10" r="3" />
          <circle cx="10" cy="10" r="0.75" fill="currentColor" />
        </>
      );
  }
}

/** Original geometric mark for a sample bot, with an optional state dot. */
export function BotAvatar({
  mark,
  state,
  size = "md",
}: {
  readonly mark: BotMark;
  readonly state?: BotState;
  readonly size?: "md" | "lg";
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        `
          relative flex shrink-0 items-center justify-center rounded-md border
          border-border bg-card text-foreground
        `,
        size === "md" ? "h-8 w-8" : "h-10 w-10",
      )}
    >
      <svg
        viewBox="0 0 20 20"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
        className={cn(size === "md" ? "size-5" : "size-6")}
      >
        <MarkGlyph mark={mark} />
      </svg>
      {state === undefined ? null : (
        <span
          className={cn(
            `
              absolute -right-0.5 -bottom-0.5 h-2 w-2 rounded-full border
              border-card
            `,
            stateDot[state],
          )}
        />
      )}
    </span>
  );
}
