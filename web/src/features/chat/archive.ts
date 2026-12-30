import type { Item } from "./timeline";

/** Shows something still under way: a reply, an action, or an approval. */
function underWay(item: Item): boolean {
  switch (item.type) {
    case "reply":
      return item.state === "streaming";
    case "tool":
      return item.outcome === null && !item.settled;
    case "picture":
      return item.state === "making";
    case "approval":
      return (
        item.decision === null ||
        (item.decision.approve && item.outcome === null)
      );
    default:
      return false;
  }
}

/** Older messages as shown, and the entries whose end was not loaded. */
export interface Archive {
  readonly items: readonly Item[];
  /** Keys of actions and approvals that show no progress and take no decision. */
  readonly clipped: ReadonlySet<string>;
}

/**
 * Settles a stretch of older messages that ends before the latest ones.
 * What looks under way at its end may have finished past it: an entry the
 * live log `live` also holds takes its state from there, a reply that is not
 * shows only what arrived, if anything, and an action or approval that is not
 * is clipped.
 */
export function settleArchive(
  items: readonly Item[],
  live: readonly Item[],
): Archive {
  const clipped = new Set<string>();
  let latest: Map<string, Item> | null = null;
  const settled = items.flatMap((item): Item | readonly Item[] => {
    if (!underWay(item)) {
      return item;
    }
    latest ??= new Map(live.map((entry) => [entry.key, entry]));
    const current = latest.get(item.key);
    if (item.type === "reply") {
      if (current?.type === "reply") {
        return current;
      }
      return item.text.trim() === "" && item.fallbacks.length === 0
        ? []
        : { ...item, state: "done" };
    }
    if (item.type === "picture") {
      // Its step tells what is known; a picture there is stands below it.
      return current?.type === "picture" ? current : [];
    }
    if (item.type === "tool" && current?.type === "tool") {
      return {
        ...item,
        outcome: current.outcome,
        settled: current.settled,
        interrupted: current.interrupted,
        unclear: current.unclear,
        ...(current.elapsedMs === undefined
          ? {}
          : { elapsedMs: current.elapsedMs }),
      };
    }
    if (item.type === "approval" && current?.type === "approval") {
      return { ...item, decision: current.decision, outcome: current.outcome };
    }
    clipped.add(item.key);
    return item;
  });
  return { items: settled, clipped };
}
