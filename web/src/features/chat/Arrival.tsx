import { useState, type ReactNode } from "react";

import { cn } from "../../ui";

const EFFECTS = {
  rise: "animate-rise-in",
  fade: "animate-fade-in",
} as const;

/**
 * A box whose content arrives softly, once: when it first shows while
 * `arriving`. The animation is taken off as it ends, or as `arriving` does,
 * because browsers would play it again each time a hidden pane shows. A later
 * `arriving` starts nothing.
 */
export function Arrival({
  arriving,
  effect = "rise",
  className,
  children,
}: {
  readonly arriving: boolean;
  readonly effect?: keyof typeof EFFECTS;
  readonly className?: string;
  readonly children: ReactNode;
}) {
  const [playing, setPlaying] = useState(arriving);
  if (playing && !arriving) {
    setPlaying(false);
  }
  return (
    <div
      className={cn(className, playing && EFFECTS[effect])}
      onAnimationEnd={(event) => {
        // Animations of what is inside bubble up here too.
        if (event.target === event.currentTarget) {
          setPlaying(false);
        }
      }}
    >
      {children}
    </div>
  );
}
