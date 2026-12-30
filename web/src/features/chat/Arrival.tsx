import { useLayoutEffect, useState, type ReactNode, type Ref } from "react";

import { cn } from "../../ui";

const EFFECTS = {
  rise: "animate-rise-in",
  send: "motion-safe:animate-send-in",
  fade: "animate-fade-in",
} as const;

/**
 * A box whose content arrives softly, once: when it first shows while
 * `arriving`. The animation is taken off as it ends, or as `arriving` does,
 * because browsers would play it again each time a hidden pane shows. A later
 * `arriving` starts nothing.
 */
export function Arrival({
  ref,
  arriving,
  effect = "rise",
  className,
  children,
}: {
  readonly ref?: Ref<HTMLDivElement>;
  readonly arriving: boolean;
  readonly effect?: keyof typeof EFFECTS;
  readonly className?: string;
  readonly children: ReactNode;
}) {
  // A motion-safe animation never ends if skipped or cancelled. Retire it
  // anyway so changing the preference later cannot replay old sends.
  const [reduced] = useState(() =>
    arriving && effect === "send" && "matchMedia" in window
      ? window.matchMedia("(prefers-reduced-motion: reduce)")
      : null,
  );
  const [playing, setPlaying] = useState(arriving && !reduced?.matches);
  useLayoutEffect(() => {
    if (!playing || reduced === null) return;
    const stop = () => {
      setPlaying(false);
    };
    reduced.addEventListener("change", stop);
    return () => {
      reduced.removeEventListener("change", stop);
    };
  }, [playing, reduced]);
  if (playing && !arriving) {
    setPlaying(false);
  }
  return (
    <div
      ref={ref}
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
