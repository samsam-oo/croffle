import { useState } from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { Near } from "./Near";

/** How many lines of a long text are drawn at a time. */
const DRAWN = 300;

/**
 * Lines of code or output as they are, untrusted plain text, which scroll
 * sideways rather than wrap. Of an edit, those that came and went have a tint
 * beside their sign.
 */
export function Lines({
  lines,
  edit = false,
  label,
  flush = false,
}: {
  readonly lines: readonly string[];
  readonly edit?: boolean;
  /** What they are, for assistive technology. */
  readonly label: string;
  /** From edge to edge of what they are in. */
  readonly flush?: boolean;
}) {
  return (
    <div
      // Focusable, so that the arrow keys scroll it too.
      tabIndex={0}
      role="region"
      aria-label={label}
      className={cn(
        `
          overflow-x-auto overscroll-x-contain bg-surface-sunken py-1 font-mono
          text-xs leading-normal text-foreground select-text
          focus-visible:inset-ring-2 focus-visible:inset-ring-ring
          focus-visible:outline-transparent
        `,
        !flush && "rounded-lg",
      )}
    >
      <div className="w-max min-w-full">
        {lines.map((line, index) => (
          <div
            // Lines never move; the position is their identity.
            key={index}
            className={cn(
              "min-h-5 px-3 py-0.5 whitespace-pre",
              edit && line.startsWith("+") && "bg-success/15",
              edit && line.startsWith("-") && "bg-destructive/15",
              edit && line.startsWith("\\") && "text-muted-foreground",
            )}
          >
            <PlainText
              text={
                edit && /^[-+]/u.test(line)
                  ? `${line.charAt(0)} ${line.slice(1)}`
                  : line
              }
            />
          </div>
        ))}
      </div>
    </div>
  );
}

/** As `Lines`, but draws more of them only as the reader gets near. */
export function LongLines(props: Parameters<typeof Lines>[0]) {
  const { lines } = props;
  const [drawn, setDrawn] = useState(DRAWN);
  return (
    <>
      <Lines {...props} lines={lines.slice(0, drawn)} />
      {drawn < lines.length ? (
        <Near
          key={drawn}
          onNear={() => {
            setDrawn(drawn + DRAWN);
          }}
        />
      ) : null}
    </>
  );
}

/** Stands in for what loads, or says that it did not. */
export function Loading({
  failed,
  onRetry,
}: {
  readonly failed: boolean;
  readonly onRetry: () => void;
}) {
  const t = useT();
  return failed ? (
    <p role="alert" className="flex items-center gap-2 px-3 py-2 text-sm">
      <span className="min-w-0 text-destructive">{t("work.loadFailed")}</span>
      <Button variant="outline" size="sm" onClick={onRetry}>
        {t("common.tryAgain")}
      </Button>
    </p>
  ) : (
    <p role="status" className="px-3 py-2 text-sm text-muted-foreground">
      {t("common.loading")}
    </p>
  );
}
