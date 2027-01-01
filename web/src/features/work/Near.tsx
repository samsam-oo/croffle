import { useEffect, useEffectEvent, useRef } from "react";

/** How far outside the view something already counts as near it. */
const AHEAD = "600px";

/** An empty mark in what scrolls, which tells when it is about to show. */
export function Near({ onNear }: { readonly onNear: () => void }) {
  const mark = useRef<HTMLDivElement>(null);
  const tell = useEffectEvent(onNear);
  useEffect(() => {
    const element = mark.current;
    if (element === null) return undefined;
    if (typeof IntersectionObserver === "undefined") {
      tell();
      return undefined;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some(({ isIntersecting }) => isIntersecting)) tell();
      },
      { rootMargin: AHEAD },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);
  return <div ref={mark} aria-hidden="true" className="h-0.5 shrink-0" />;
}
