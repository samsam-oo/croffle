import type { Engine } from "../connection";
import { cn } from "../../ui";

/** What the strip says while the device is not connected; nothing once it is. */
const labels: Readonly<
  Partial<
    Record<Engine["status"], { readonly name: string; readonly tone: string }>
  >
> = {
  connecting: { name: "Connecting", tone: "text-primary" },
  offline: { name: "Reconnecting", tone: "text-warning" },
};

/**
 * The connection while it is not up: a thin indeterminate progress strip over
 * the top edge of the workspace, so it takes no space, and a polite status
 * for assistive technology. A connected device shows nothing. Rendered
 * inside a positioned box, so the visually hidden status stays contained.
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
          className={cn("progress-strip", label.tone)}
        />
      )}
    </div>
  );
}
