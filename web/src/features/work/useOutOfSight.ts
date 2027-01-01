import { useEffect, useState, type RefObject } from "react";

const NONE: ReadonlySet<string> = new Set();

/**
 * Which of the elements with `data-sight` in the scroller `root` are scrolled
 * out of it, by more than half. `names`, all of them in one string, changes
 * with what there is to look at.
 */
export function useOutOfSight(
  root: RefObject<HTMLElement | null>,
  names: string,
): ReadonlySet<string> {
  const [hidden, setHidden] = useState(NONE);
  useEffect(() => {
    const scroller = root.current;
    if (
      scroller === null ||
      names === "" ||
      typeof IntersectionObserver === "undefined"
    ) {
      return undefined;
    }
    const out = new Set<string>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const { target, intersectionRatio } of entries) {
          const name = target.getAttribute("data-sight") ?? "";
          if (intersectionRatio < 0.5) out.add(name);
          else out.delete(name);
        }
        setHidden(new Set(out));
      },
      { root: scroller, threshold: 0.5 },
    );
    for (const element of scroller.querySelectorAll("[data-sight]")) {
      observer.observe(element);
    }
    return () => {
      observer.disconnect();
      setHidden(NONE);
    };
  }, [root, names]);
  return hidden;
}

/** Scrolls the element `name` of the scroller `root` into it, sideways. */
export function bringIntoSight(
  root: RefObject<HTMLElement | null>,
  name: string,
): void {
  for (const element of root.current?.querySelectorAll("[data-sight]") ?? []) {
    if (
      element.getAttribute("data-sight") === name &&
      typeof element.scrollIntoView === "function"
    ) {
      element.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }
}
