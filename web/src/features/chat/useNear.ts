import { useEffect, useState, type RefObject } from "react";

/**
 * Whether `target` is in the log's view or within one view of it; null while
 * that is not known yet.
 */
export function useNear(target: RefObject<HTMLElement | null>): boolean | null {
  const [near, setNear] = useState<boolean | null>(() =>
    typeof IntersectionObserver === "undefined" ? true : null,
  );
  useEffect(() => {
    const element = target.current;
    if (element === null || typeof IntersectionObserver === "undefined") {
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        setNear(entries.at(-1)?.isIntersecting === true);
      },
      { root: element.closest('[role="log"]'), rootMargin: "100% 0px" },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [target]);
  return near;
}
