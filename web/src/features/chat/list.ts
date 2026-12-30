/**
 * Lists of a draft: the next item on a new line, and deeper or shallower
 * ones. Pure functions over the text and its selection, as in format.ts.
 */
import { draftInk } from "./draftInk";
import type { Draft } from "./format";
import { parseAction } from "./text";

/** The marks of the quotes a line is in, white space in them included. */
const QUOTE = /^(?: {0,3}>[ \t]?)*/u;
/**
 * A list item's marker. A number has at most three digits, as a longer one is
 * more likely a year.
 */
const MARKER =
  /^([ \t]*)(?:([-*+])|(\d{1,3})([.)]))([ \t]+)(\[[ xX]\][ \t]+)?/u;
const RULE = /^[ \t]*([-*])(?:[ \t]*\1){2,}[ \t]*$/u;

interface Item {
  readonly quote: string;
  /** Columns before its marker. */
  readonly indent: number;
  readonly bullet: string;
  /** Of a numbered item; null of a bulleted one. */
  readonly number: number | null;
  readonly delimiter: string;
  readonly gap: string;
  readonly task: boolean;
  /** The length of all that is before its text. */
  readonly head: number;
  /** The column its text starts at, where a list in it has its markers. */
  readonly content: number;
}

function quoteOf(line: string): string {
  return QUOTE.exec(line)?.[0] ?? "";
}

function depth(quote: string): number {
  return quote.replaceAll(/[^>]/gu, "").length;
}

function width(space: string): number {
  let columns = 0;
  for (const char of space) {
    columns += char === "\t" ? 4 - (columns % 4) : 1;
  }
  return columns;
}

function itemOf(line: string): Item | null {
  const quote = quoteOf(line);
  const rest = line.slice(quote.length);
  const found = RULE.test(rest) ? null : MARKER.exec(rest);
  if (found === null) {
    return null;
  }
  const [all, space = "", bullet = "", number, delimiter = "", gap = "", task] =
    found;
  const indent = width(space);
  return {
    quote,
    indent,
    bullet,
    number: number === undefined ? null : Number(number),
    delimiter,
    gap,
    task: task !== undefined,
    head: quote.length + all.length,
    content:
      indent +
      (number ?? bullet).length +
      delimiter.length +
      (gap.length > 4 ? 1 : gap.length),
  };
}

function markerOf({ bullet, delimiter }: Item, number: number | null): string {
  return number === null ? bullet : `${number.toString()}${delimiter}`;
}

/** The lines of `text`, and which of them the selection is in. */
function linesOf({ text, start, end }: Draft) {
  const lines = text.split("\n");
  const at = (position: number) =>
    text.slice(0, position).split("\n").length - 1;
  const first = at(start);
  const from = start === 0 ? 0 : text.lastIndexOf("\n", start - 1) + 1;
  // A selection up to the start of a line takes in none of it.
  const last = Math.max(first, at(end > start ? end - 1 : end));
  return { lines, first, last, from };
}

/** Whether what is on that line is text, not code or a command. */
function plain(text: string, line: number): boolean {
  return (
    parseAction(text) === null && draftInk(text, []).lines[line]?.code === false
  );
}

/** Goes up from the items above `index` that are in the same quote. */
function* above(lines: readonly string[], index: number, quote: string) {
  for (let at = index - 1; at >= 0; at -= 1) {
    const line = lines[at] ?? "";
    if (depth(quoteOf(line)) !== depth(quote)) {
      return;
    }
    const item = itemOf(line);
    const rest = line.slice(quoteOf(line).length);
    if (item !== null) {
      yield item;
    } else if (/^\S/u.test(rest)) {
      return;
    }
  }
}

/** The number of an item at `indent` on line `index`: after those above. */
function numberAt(
  lines: readonly string[],
  index: number,
  quote: string,
  indent: number,
): number {
  for (const item of above(lines, index, quote)) {
    if (item.indent <= indent) {
      return item.indent === indent && item.number !== null
        ? item.number + 1
        : 1;
    }
  }
  return 1;
}

/**
 * Where Tab (1) or Shift+Tab (-1) puts an item: under the item before it, or
 * beside the one it is in. The same place where it is as deep as it can be;
 * null where there is no list to move it in.
 */
function indentOf(
  lines: readonly string[],
  index: number,
  item: Item,
  by: 1 | -1,
): number | null {
  if (by === -1 && item.indent === 0) {
    return null;
  }
  for (const other of above(lines, index, item.quote)) {
    if (by === 1 && other.indent <= item.indent) {
      return Math.max(item.indent, other.content);
    }
    if (by === -1 && other.indent < item.indent) {
      return other.indent;
    }
  }
  return by === 1 ? null : 0;
}

/**
 * The draft with the selected items one level deeper or shallower, numbered
 * for their new place. The same draft where the first is as deep as it can
 * be, so the key does nothing else; null where the key is not the list's:
 * outside of one, on its first item, and for Shift+Tab on its top level.
 */
export function shiftItems(draft: Draft, by: 1 | -1): Draft | null {
  const { lines, first, last, from } = linesOf(draft);
  const item = itemOf(lines[first] ?? "");
  if (item === null || !plain(draft.text, first)) {
    return null;
  }
  const indent = indentOf(lines, first, item, by);
  if (indent === null) {
    return null;
  }
  const delta = indent - item.indent;
  if (delta === 0) {
    return draft;
  }
  let { start, end } = draft;
  for (let index = first; index <= last; index += 1) {
    const line = lines[index] ?? "";
    const quote = quoteOf(line);
    const rest = line.slice(quote.length);
    if (rest.trim() === "") {
      continue;
    }
    const moving = itemOf(line);
    const space = /^[ \t]*/u.exec(rest)?.[0] ?? "";
    const to = Math.max(0, width(space) + delta);
    const text =
      moving === null || moving.number === null
        ? rest.slice(space.length)
        : `${markerOf(moving, numberAt(lines, index, quote, to))}${rest.slice(space.length + markerOf(moving, moving.number).length)}`;
    const next = quote + " ".repeat(to) + text;
    lines[index] = next;
    const grown = next.length - line.length;
    if (index === first) {
      start = Math.max(from + quote.length, start + grown);
    }
    end += grown;
  }
  return { text: lines.join("\n"), start, end: Math.max(start, end) };
}

/**
 * The draft with a line break that goes on with the list or quote the caret
 * is in. In an item or quote without text it ends that instead: a nested item
 * moves out one level, any other loses its marks, and an empty line keeps
 * what follows from still being part of the text before it. Null where a line
 * break is only that.
 */
export function continueLine(draft: Draft): Draft | null {
  const { text, start, end } = draft;
  const { lines, first, from } = linesOf(draft);
  const line = lines[first] ?? "";
  const item = itemOf(line);
  const quote = quoteOf(line);
  const head = item?.head ?? quote.length;
  if (head === 0 || start - from < head || !plain(text, first)) {
    return null;
  }
  if (start === end && line.slice(head).trim() === "") {
    const out = item === null ? null : shiftItems(draft, -1);
    if (out !== null) {
      return out;
    }
    const kept = item === null ? "" : quote;
    const before = first === 0 ? "" : (lines[first - 1] ?? "");
    const open =
      item === null
        ? quoteOf(before) !== ""
        : /^[ \t]+\S/u.test(before.slice(quoteOf(before).length)) ||
          itemOf(before) !== null;
    const next = (open ? `${kept.trimEnd()}\n` : "") + kept;
    const caret = from + next.length;
    return {
      text: text.slice(0, from) + next + text.slice(from + line.length),
      start: caret,
      end: caret,
    };
  }
  const next =
    item === null
      ? quote
      : `${quote}${" ".repeat(item.indent)}${markerOf(item, item.number === null ? null : item.number + 1)}${item.gap}${item.task ? "[ ] " : ""}`;
  const caret = start + 1 + next.length;
  return {
    text: `${text.slice(0, start)}\n${next}${text.slice(end)}`,
    start: caret,
    end: caret,
  };
}
