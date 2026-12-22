import type { ComponentProps, ReactNode } from "react";

import { cn } from "../../ui";

/** Radii of one ring family; two offset families interfere into a moiré. */
const RINGS = Array.from({ length: 40 }, (_, index) => 6 + index * 5);

/**
 * The standby pattern: two offset sets of fine concentric rings in the
 * monitor ink. It marks an idle screen and never stands in for one.
 */
export function Moire() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 320 180"
      preserveAspectRatio="xMidYMid slice"
      fill="none"
      stroke="currentColor"
      strokeWidth="0.6"
      className="absolute inset-0 h-full w-full"
    >
      <g strokeOpacity="0.16">
        {RINGS.map((r) => (
          <circle key={r} cx="136" cy="98" r={r} />
        ))}
      </g>
      <g strokeOpacity="0.12">
        {RINGS.map((r) => (
          <circle key={r} cx="186" cy="80" r={r} />
        ))}
      </g>
    </svg>
  );
}

/** The 16:9 screen surface shared by the standby and the live viewer. */
export function MonitorFrame({
  className,
  children,
  ...props
}: ComponentProps<"div">) {
  return (
    <div
      className={cn(
        `
          relative aspect-video w-full overflow-hidden rounded-xl bg-monitor
          text-monitor-foreground
        `,
        className,
      )}
      {...props}
    >
      {children}
    </div>
  );
}

/** An idle monitor: the moiré with centered content on top. */
export function Standby({
  className,
  children,
}: {
  readonly className?: string;
  readonly children: ReactNode;
}) {
  return (
    <MonitorFrame className={cn(className)}>
      <Moire />
      <div
        className="
          relative flex h-full w-full flex-col items-center justify-center gap-3
          p-6 text-center
        "
      >
        {children}
      </div>
    </MonitorFrame>
  );
}
