/** The croffle mark: a waffle-pressed square, drawn as an original line glyph. */
export function CroffleMark() {
  return (
    <span
      aria-hidden="true"
      className="
        flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-primary
        text-primary-foreground
      "
    >
      <svg
        viewBox="0 0 20 20"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        className="size-5"
      >
        <rect x="3.5" y="3.5" width="13" height="13" rx="3.5" />
        <path
          d="M7.83 3.5v13M12.17 3.5v13M3.5 7.83h13M3.5 12.17h13"
          strokeOpacity="0.55"
        />
      </svg>
    </span>
  );
}
