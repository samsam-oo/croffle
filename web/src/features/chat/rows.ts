import type { PendingSend } from "../connection";
import { sameElements } from "./kept";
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

/** A row with what it takes from the rows around it. */
export interface RowView extends Pick<Row, "item" | "tools"> {
  /** Stays the same as a message sent from here becomes its event. */
  readonly key: string;
  /** The time of the first entry of a new day, whose date shows above it. */
  readonly day: number | undefined;
  /** First of its author's consecutive messages, or a card of its own. */
  readonly start: boolean;
  /** Last of its author's consecutive messages, or a card of its own. */
  readonly end: boolean;
  /** Answers the automation note right above it, so it sits close to it. */
  readonly prompted: boolean;
  /** What `item` is of while it waits for its event, or was not sent. */
  readonly pending: PendingSend | undefined;
}

/** Neighbouring rows that render together. */
export interface RowGroup {
  readonly id: number;
  readonly rows: readonly RowView[];
}

/** How many rows a group takes in. */
const GROUP = 20;

function sameView(a: RowView, b: RowView): boolean {
  return (
    a.item === b.item &&
    a.day === b.day &&
    a.start === b.start &&
    a.end === b.end &&
    a.prompted === b.prompted &&
    a.pending === b.pending &&
    sameElements(a.tools, b.tools)
  );
}

/**
 * The rows of a log in groups, so that a change renders the group it is in
 * and not the whole log. A row stays in its group for as long as it is shown,
 * since moving to another would make a new element of it: rows that come at
 * either end fill the last group there or start one.
 */
export class RowGroups {
  #known: ReadonlyMap<string, readonly [RowView, number]> = new Map();
  #groups: ReadonlyMap<number, RowGroup> = new Map();
  #next = 0;

  /** The `rows` in groups; a row or group as before is the same object. */
  of(rows: readonly RowView[]): readonly RowGroup[] {
    const known = new Map<string, readonly [RowView, number]>();
    const groups = new Map<number, RowView[]>();
    let id = -1;
    let group: RowView[] = [];
    for (const row of rows) {
      const [last, home] = this.#known.get(row.key) ?? [];
      // One that moved past others goes on with its new neighbours.
      const opens = home !== undefined && !groups.has(home);
      if (
        groups.size === 0 ||
        opens ||
        (home === undefined && group.length >= GROUP)
      ) {
        id = opens ? home : this.#next;
        this.#next = Math.max(this.#next, id + 1);
        group = [];
        groups.set(id, group);
      }
      const view = last !== undefined && sameView(last, row) ? last : row;
      known.set(row.key, [view, id]);
      group.push(view);
    }
    const before = this.#groups;
    this.#known = known;
    this.#groups = new Map(
      Array.from(groups, ([at, own]) => {
        const last = before.get(at);
        return [
          at,
          last !== undefined && sameElements(last.rows, own)
            ? last
            : { id: at, rows: own },
        ];
      }),
    );
    return Array.from(this.#groups.values());
  }
}
