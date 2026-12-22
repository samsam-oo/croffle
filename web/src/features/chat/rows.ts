import type { Shot } from "../screen/shots";
import type { Item } from "./timeline";

export type Tool = Extract<Item, { type: "tool" }>;

/** Tool calls in a row from which they show as one group. */
const GROUPED = 3;

/** One entry of the list as shown: an item, or a group of tool calls. */
export interface Row {
  /** The item shown, or the group's first tool call. */
  readonly item: Item;
  /** Where `item` is among the items. */
  readonly index: number;
  /** A group's tool calls, in order; null for an item of its own. */
  readonly tools: readonly Tool[] | null;
  /** Stays the same while a group grows at either end. */
  readonly id: string;
}

/**
 * The tool call each group was first shown with. A group that grows upward,
 * as older messages load, still goes by it and so stays open.
 */
export class GroupLeads {
  readonly #keys = new Set<string>();

  /** The key of the call among `tools` their group goes by. */
  of(tools: readonly [Tool, ...Tool[]]): string {
    const lead = tools.find((tool) => this.#keys.has(tool.key)) ?? tools[0];
    this.#keys.add(lead.key);
    return lead.key;
  }
}

/** Whether `item` belongs to what `shot` was taken after. */
function precedes(item: Item, shot: Shot): boolean {
  switch (item.type) {
    case "tool":
      return item.botId === shot.botId;
    case "approval":
      return item.byBot;
    case "reply":
      // During the turn its words go on below the screenshots; at the end
      // they stand above the last one.
      return shot.last && item.botId === shot.botId;
    default:
      return false;
  }
}

/**
 * The step screenshots to show below each row, by the key of its item: each
 * after the last call of its turn logged before it, or, taken as the turn
 * ended, after the bot's last words. One whose turn is not among the rows is
 * left out. The row of the newest one comes last.
 */
export function placeShots(
  rows: readonly Row[],
  shots: readonly Shot[],
): ReadonlyMap<string, readonly Shot[]> {
  const placed = new Map<string, Shot[]>();
  for (const shot of shots) {
    const key = rows.findLast(
      ({ item, tools }) =>
        precedes(item, shot) &&
        BigInt(item.key) <= shot.cursor &&
        BigInt((tools?.at(-1) ?? item).key) >= shot.turn,
    )?.item.key;
    if (key !== undefined) {
      const before = placed.get(key) ?? [];
      placed.delete(key);
      placed.set(key, [...before, shot]);
    }
  }
  return placed;
}

/**
 * The rows the `items` show as: three or more tool calls of one bot in a row
 * form a group, everything else stands alone. Whatever shows between two
 * calls, a day starting in `breaks` included, parts them.
 */
export function rowsOf(
  items: readonly Item[],
  breaks: ReadonlyMap<string, number>,
  leads: GroupLeads,
): readonly Row[] {
  const rows: Row[] = [];
  const alone = (item: Item, index: number) => {
    rows.push({ item, index, tools: null, id: item.key });
  };
  // Items before this index are already in a group.
  let grouped = 0;
  items.forEach((item, index) => {
    if (index < grouped) {
      return;
    }
    if (item.type !== "tool") {
      alone(item, index);
      return;
    }
    const tools: [Tool, ...Tool[]] = [item];
    let end = index + 1;
    for (
      let next = items[end];
      next?.type === "tool" &&
      next.botId === item.botId &&
      !breaks.has(next.key);
      next = items[end]
    ) {
      tools.push(next);
      end += 1;
    }
    if (tools.length < GROUPED) {
      alone(item, index);
      return;
    }
    rows.push({ item, index, tools, id: leads.of(tools) });
    grouped = end;
  });
  return rows;
}
