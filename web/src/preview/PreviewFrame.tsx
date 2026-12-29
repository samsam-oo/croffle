import { Monitor, Smartphone } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Button, cn } from "../ui";
import "./preview.css";

const WIDTHS = [
  { id: "desktop", label: "Desktop", Icon: Monitor },
  { id: "mobile", label: "Mobile 390", Icon: Smartphone },
] as const;

/**
 * A slim width switch over a frame holding a preview page, so media queries
 * see the true width. The frame stays mounted, so switching keeps its state.
 * The frame shares this origin's saved theme, so a reload of either page
 * restores the choice.
 */
export function PreviewFrame({
  title,
  src,
  children,
}: {
  /** The accessible name of the frame. */
  readonly title: string;
  readonly src: string;
  /** More controls, beside the width switch. */
  readonly children?: ReactNode;
}) {
  const [width, setWidth] = useState<(typeof WIDTHS)[number]["id"]>("desktop");
  return (
    <div
      className="
        app-viewport flex flex-col edge-top edge-right edge-bottom edge-left
        bg-muted
      "
    >
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-3 py-1">
        <span className="text-xs font-medium text-muted-foreground">
          Design preview · fixture data
        </span>
        {children}
        <div
          role="group"
          aria-label="Preview width"
          className="ml-auto flex items-center gap-1"
        >
          {WIDTHS.map(({ id, label, Icon }) => (
            <Button
              key={id}
              variant="ghost"
              size="sm"
              aria-pressed={width === id}
              onClick={() => {
                setWidth(id);
              }}
            >
              <Icon aria-hidden="true" className="size-4" />
              {label}
            </Button>
          ))}
        </div>
      </div>
      <div className="flex min-h-0 flex-1 flex-col items-center">
        <iframe
          title={title}
          src={src}
          data-preview-width={width}
          className={cn(
            "flex-1 bg-background",
            width === "desktop" ? "w-full" : "mb-3 rounded-2xl",
          )}
        />
      </div>
    </div>
  );
}
