import type { Engine } from "../connection";
import { cn } from "../../ui";

/** What to show while the device is not connected; nothing once it is. */
const labels: Readonly<
  Partial<
    Record<Engine["status"], { readonly name: string; readonly tone: string }>
  >
> = {
  connecting: { name: "Connecting", tone: "text-primary" },
  offline: { name: "Reconnecting", tone: "text-warning" },
};

/**
 * Dots on narrow screens, a strip on wide ones. The overlay takes no space
 * and keeps the visually hidden, polite status inside the workspace.
 */
export function ConnectionStatus({
  status,
}: {
  readonly status: Engine["status"];
}) {
  const label = labels[status];
  return (
    <div className="pointer-events-none absolute connection-edge z-overlay">
      <p role="status" className="sr-only">
        {label === undefined ? "" : `${label.name} to the engine…`}
      </p>
      {label === undefined ? null : (
        <div
          role="progressbar"
          aria-label={label.name}
          className={cn("lg:progress-strip", label.tone)}
        >
          <span />
        </div>
      )}
    </div>
  );
}
