import type { PendingSend } from "../connection";
import type { InRun } from "./ActivityRow";
import type { BotWaitNotes } from "./botWaitRows";
import type { ForkLink } from "./fork";
import { same, sameElements } from "./kept";
import type { Dim } from "./LogItem";
import type { Reaction } from "./reactionState";
import type { Quoted } from "./ReplyQuote";
import type { Item, Notice } from "./timeline";

export type Tool = Extract<Item, { type: "tool" }>;

/** One entry of the list as shown: an item, or a group of the same kind. */
export interface Row {
  /** The item shown, or the first one of the group. */
  readonly item: Item;
  /** Where `item` is among the items. */
  readonly index: number;
  /** A group's tool calls, one or more, in order; empty for any other item. */
  readonly tools: readonly Tool[];
  /** A group's notices, likewise. */
  readonly notices: readonly Notice[];
  /** Stays the same while a group grows at either end. */
  readonly id: string;
}

/**
 * The item each group was first shown with. A group that grows
 * upward, as older messages load, still goes by it and so stays as the user
 * left it.
 */
export class GroupLeads {
  readonly #keys = new Set<string>();

  /** The key of the one among `items` their group goes by. */
  of(items: readonly [Item, ...Item[]]): string {
    const lead = items.find((item) => this.#keys.has(item.key)) ?? items[0];
    this.#keys.add(lead.key);
    return lead.key;
  }
}

/** Keys of the items that something stands right above. */
type Breaks = Pick<ReadonlySet<string>, "has">;

/**
 * `first`, which is at `index`, and the items right after it that `joins`
 * takes, up to one in `breaks`.
 */
function runOf<T extends Item>(
  items: readonly Item[],
  index: number,
  first: T,
  breaks: Breaks,
  joins: (item: Item) => item is T,
): [T, ...T[]] {
  const run: [T, ...T[]] = [first];
  for (
    let next = items[index + run.length];
    next !== undefined && joins(next) && !breaks.has(next.key);
    next = items[index + run.length]
  ) {
    run.push(next);
  }
  return run;
}

/**
 * The rows the `items` show as: tool calls of one bot in a row form a group,
 * also a single one, and so do its notices. Compactions in a row show once;
 * everything else stands alone.
 * Whatever shows between two of them, also what stands above those in
 * `breaks`, parts them.
 */
export function rowsOf(
  items: readonly Item[],
  breaks: Breaks,
  leads: GroupLeads,
): readonly Row[] {
  const rows: Row[] = [];
  // Items before this index are already in a group.
  let grouped = 0;
  items.forEach((item, index) => {
    if (index < grouped) {
      return;
    }
    if (item.type === "notice") {
      const notices = runOf(
        items,
        index,
        item,
        breaks,
        (next): next is Notice => next.type === "notice" && next.by === item.by,
      );
      rows.push({ item, index, tools: [], notices, id: leads.of(notices) });
      grouped = index + notices.length;
      return;
    }
    if (item.type === "context_compacted") {
      const same = runOf(
        items,
        index,
        item,
        breaks,
        (next): next is typeof item => next.type === "context_compacted",
      );
      rows.push({ item, index, tools: [], notices: [], id: leads.of(same) });
      grouped = index + same.length;
      return;
    }
    if (item.type !== "tool") {
      rows.push({ item, index, tools: [], notices: [], id: item.key });
      return;
    }
    const tools = runOf(
      items,
      index,
      item,
      breaks,
      (next): next is Tool => next.type === "tool" && next.botId === item.botId,
    );
    rows.push({ item, index, tools, notices: [], id: leads.of(tools) });
    grouped = index + tools.length;
  });
  return rows;
}

/**
 * Whether an item shows as a row of activity (see ActivityRow) rather than as
 * a message or a card.
 */
export function isActivity({ type }: Item): boolean {
  return (
    type === "tool" ||
    type === "notice" ||
    type === "job" ||
    type === "automation" ||
    type === "context_compacted"
  );
}

/** A row with what it takes from the rows around it. */
export interface RowView
  extends Pick<Row, "item" | "tools" | "notices">, InRun {
  /** Stays the same as a message sent from here becomes its event. */
  readonly key: string;
  /** The time of the first entry of a new day, whose date shows above it. */
  readonly day: number | undefined;
  /**
   * First of its author's consecutive messages, whatever steps came before,
   * which has its avatar; or the step that opens them, or a card of its own.
   */
  readonly start: boolean;
  /** Last of its author's consecutive messages, or a card of its own. */
  readonly end: boolean;
  /** Last message of its author before someone else's, whatever steps follow. */
  readonly last: boolean;
  /** Activity stands right above it, so it sits close. */
  readonly prompted: boolean;
  /** What `item` is of while it waits for its event, or was not sent. */
  readonly pending: PendingSend | undefined;
  /** The message that `item` answers, if any. */
  readonly quoted: Quoted | undefined;
  /** What was given it, if anything. */
  readonly reactions: readonly Reaction[] | undefined;
  readonly dim: Dim;
  /** What a forked chat has from its source ends above it. */
  readonly forked: boolean;
  /** What is about to be taken back starts with it. */
  readonly goes: boolean;
  /** The chats forked from it, if any. */
  readonly forks: readonly ForkLink[] | undefined;
  /** One status and the full-reply actions anchored to this turn. */
  readonly botWaits?: BotWaitNotes | undefined;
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
    a.last === b.last &&
    a.prompted === b.prompted &&
    a.above === b.above &&
    a.below === b.below &&
    a.pending === b.pending &&
    a.dim === b.dim &&
    a.forked === b.forked &&
    a.goes === b.goes &&
    same(a.quoted, b.quoted) &&
    same(a.reactions, b.reactions) &&
    same(a.forks, b.forks) &&
    same(a.botWaits, b.botWaits) &&
    sameElements(a.tools, b.tools) &&
    sameElements(a.notices, b.notices)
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
