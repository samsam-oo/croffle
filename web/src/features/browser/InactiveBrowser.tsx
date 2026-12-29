import { MoonStar, RotateCw } from "lucide-react";
import type { RefObject } from "react";

import { Button } from "../../ui";
import { Standby } from "../screen/Monitor";
import { ViewerContent, type ViewerProps } from "../screen/ViewerFrame";

const STATUS = { label: "Inactive", tone: "ended" } as const;

/**
 * What the large view shows once the engine ended it because nobody used the
 * browser. It holds no connection: only `onRetry` leads to another one.
 */
export function InactiveBrowser({
  title,
  onRetry,
  button,
}: Pick<ViewerProps, "title" | "onRetry"> & {
  /** Gets the button, which can take the focus the live view had. */
  readonly button: RefObject<HTMLButtonElement | null>;
}) {
  return (
    <ViewerContent
      title={title}
      status={STATUS}
      interactive={false}
      onExit={() => undefined}
      footer={
        <Button
          ref={button}
          variant="secondary"
          size="sm"
          className="ml-auto"
          onClick={onRetry}
        >
          <RotateCw aria-hidden="true" className="size-4" />
          Reconnect
        </Button>
      }
    >
      <Standby>
        <MoonStar aria-hidden="true" className="size-6" />
        {/* The time is the engine's `INACTIVE_AFTER`. */}
        <p role="status" className="max-w-full text-sm text-monitor-foreground">
          The browser is inactive after 10 minutes without activity.
        </p>
      </Standby>
    </ViewerContent>
  );
}
