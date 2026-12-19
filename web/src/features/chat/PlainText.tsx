import { reveal } from "./text";

/**
 * Renders untrusted text as plain text only: no markup, links, or
 * formatting. Control, bidirectional, and zero-width characters are shown as
 * visible code points so the text cannot look different from what it is;
 * `strict` also reveals joiners, for actions awaiting approval.
 */
export function PlainText({
  text,
  strict = false,
}: {
  readonly text: string;
  readonly strict?: boolean;
}) {
  return (
    <>
      {reveal(text, strict).map((segment, index) =>
        segment.hidden ? (
          <span
            // Segments never move; the position is their identity.
            key={index}
            className="
              rounded-sm bg-warning/10 px-1 font-mono text-xs text-warning
            "
          >
            {segment.code}
          </span>
        ) : (
          segment.text
        ),
      )}
    </>
  );
}
