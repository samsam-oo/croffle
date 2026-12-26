import type { Item } from "./timeline";

export type Tool = Extract<Item, { type: "tool" }>;

/** One entry of the list as shown: an item, or a group of tool calls. */
export interface Row {
  /** The item shown, or the group's first tool call. */
  readonly item: Item;
  /** Where `item` is among the items. */
  readonly index: number;
  /** A group's tool calls, one or more, in order; empty for any other item. */
  readonly tools: readonly Tool[];
  /** Stays the same while a group grows at either end. */
  readonly id: string;
}

/**
 * The tool call each group was first shown with. A group that grows upward,
 * as older messages load, still goes by it and so stays as the user left it.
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

/**
 * The rows the `items` show as: tool calls of one bot in a row form a group,
 * also a single one; everything else stands alone. Whatever shows between two
 * calls, a day starting in `breaks` included, parts them.
 */
export function rowsOf(
  items: readonly Item[],
  breaks: ReadonlyMap<string, number>,
  leads: GroupLeads,
): readonly Row[] {
  const rows: Row[] = [];
  // Items before this index are already in a group.
  let grouped = 0;
  items.forEach((item, index) => {
    if (index < grouped) {
      return;
    }
    if (item.type !== "tool") {
      rows.push({ item, index, tools: [], id: item.key });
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
    rows.push({ item, index, tools, id: leads.of(tools) });
    grouped = end;
  });
  return rows;
}
