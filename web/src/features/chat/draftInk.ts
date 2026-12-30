import type { Nodes, Parents } from "mdast";
import { fromMarkdown } from "mdast-util-from-markdown";

import { looksLikeCode, MARKDOWN, PLACEHOLDER } from "./markdownOptions";
import type { Span } from "./mention";
import { safeHref } from "./safeHref";

/** What a character of a draft shows as, as bits. */
export const INK = {
  strong: 1,
  slant: 2,
  struck: 4,
  link: 8,
  code: 16,
  mention: 32,
  /** A mark that says how the text around it looks. */
  faint: 64,
  /** A mark that something else stands in for. */
  hidden: 128,
  bullet: 256,
  /** The `[ ]` of a task, and also `done` for a checked one. */
  box: 512,
  done: 1024,
  /** A quote's mark that its line's own bar does not stand in for. */
  bar: 2048,
  /** What an input method is still composing. */
  composing: 4096,
} as const;

/** One line of a draft, without its line break. */
export interface InkLine extends Span {
  /** In a code block. */
  readonly code: boolean;
  /** In a quote that is not part of a list. */
  readonly quote: boolean;
}

export interface DraftInk {
  readonly lines: readonly InkLine[];
  /** The `INK` of each UTF-16 code unit. */
  readonly ink: Uint16Array;
  /** Whether anything but mentions shows other than as written. */
  readonly formatted: boolean;
}

/** An item's marker, which says so only once white space follows it. */
const MARKER = /^(?:[-*+]|\d{1,9}[.)])(?=[ \t])/u;
const TASK = /^[ \t]+(\[[ xX]\])(?=[ \t])/u;
/** An item no text follows yet, which cannot interrupt a paragraph. */
const EMPTY_ITEM = /^([ \t]*)([-*+]|1[.)])[ \t]+$/u;

/** What any Markdown that shows here has in it, so other text is not read. */
const MARKS =
  /[*_~`#>=<@]|\]\(|:\/\/|www\.|^[ \t]*(?:[-+]|\d{1,9}[.)])[ \t-]|^(?: {4}| {0,3}\t)/mu;
/** Quotes and lists in each other deeper than any draft that is one. */
const DEEP = /^[ \t]*(?:>[ \t]*|(?:[*+-]|\d{1,9}[.)])[ \t]+){33}/mu;
/**
 * The longest draft that is read, in UTF-16 code units: each key press waits
 * for it.
 */
const MAX_READ = 8000;

/**
 * How `text`, a draft, shows while it is written: read as the message will
 * be once sent (Markdown.tsx), with each mark kept, as every character has to
 * stay where the field has it. The leading `mentions` read as names. A lone
 * `-` under a paragraph, which makes that a heading, is an item about to be
 * written instead. A very long draft shows as written. What is `composing` is so whatever else it looks like.
 */
export function draftInk(
  text: string,
  mentions: readonly Span[],
  composing: Span | null = null,
): DraftInk {
  const ink = new Uint16Array(text.length);
  const lines: { start: number; end: number; code: boolean; quote: boolean }[] =
    [];
  for (let at = 0; at <= text.length;) {
    const next = text.indexOf("\n", at);
    const end = next === -1 ? text.length : next;
    lines.push({ start: at, end, code: false, quote: false });
    at = end + 1;
  }
  const add = (from: number, to: number, bits: number) => {
    for (let at = from; at < to; at += 1) {
      ink[at] = (ink[at] ?? 0) | bits;
    }
  };
  let source = "";
  let masked = 0;
  for (const { start, end } of mentions) {
    source += text.slice(masked, start) + PLACEHOLDER.repeat(end - start);
    masked = end;
  }
  source += text.slice(masked);

  /** The lines from `start` to `end`. */
  const within = (start: number, end: number) =>
    lines.filter((line) => line.end >= start && line.start < end);
  const between = (node: Parents) => {
    const start = node.children[0]?.position?.start.offset;
    const end = node.children.at(-1)?.position?.end.offset;
    return start === undefined || end === undefined ? null : { start, end };
  };
  /** Marks the content of `node` as `bits`, and what is around it as marks. */
  const wrap = (node: Parents, start: number, end: number, bits: number) => {
    const inside = between(node);
    if (inside !== null) {
      add(inside.start, inside.end, bits);
      add(start, inside.start, INK.faint);
      add(inside.end, end, INK.faint);
    }
  };

  const walk = (node: Nodes, top: boolean) => {
    const start = node.position?.start.offset;
    const end = node.position?.end.offset;
    if (start === undefined || end === undefined) {
      // An address found in the text, which lost its place.
      return;
    }
    switch (node.type) {
      case "strong":
        wrap(node, start, end, INK.strong);
        break;
      case "emphasis":
        wrap(node, start, end, INK.slant);
        break;
      case "delete":
        wrap(node, start, end, INK.struck);
        break;
      case "heading": {
        const under = lines.findLast((line) => line.start < end);
        if (
          under === undefined ||
          under.start <= start ||
          !EMPTY_ITEM.test(`${text.slice(under.start, under.end)} `)
        ) {
          wrap(node, start, end, INK.strong);
        }
        break;
      }
      case "link":
        if (
          looksLikeCode(node.url, source, start) ||
          safeHref(node.url) === null
        ) {
          return;
        }
        wrap(node, start, end, INK.link);
        break;
      case "inlineCode": {
        const marks = /^`+/u.exec(source.slice(start, end))?.[0].length ?? 0;
        add(start, end, INK.code);
        add(start, start + marks, INK.faint);
        add(end - marks, end, INK.faint);
        break;
      }
      case "code": {
        const block = within(start, end);
        for (const line of block) {
          line.code = true;
        }
        const fence = /^(?:`{3,}|~{3,})/u.exec(source.slice(start))?.[0];
        const last = block.at(-1);
        if (fence !== undefined && last !== undefined) {
          add(start, Math.min(end, block[0]?.end ?? end), INK.faint);
          const closing = source.slice(last.start, end);
          if (
            last !== block[0] &&
            /^[\s>]*(?:`{3,}|~{3,})\s*$/u.test(closing)
          ) {
            add(last.start + closing.search(/[`~]/u), end, INK.faint);
          }
        }
        break;
      }
      case "thematicBreak":
        add(start, end, INK.faint);
        break;
      case "blockquote":
        for (const line of within(start, end)) {
          line.quote ||= top;
          let at = Math.max(line.start, start);
          while (
            at < line.end &&
            (/[ \t]/u.test(text.charAt(at)) || (ink[at] ?? 0) & INK.hidden)
          ) {
            at += 1;
          }
          if (text.charAt(at) === ">") {
            add(at, at + 1, top ? INK.hidden : INK.hidden | INK.bar);
          }
        }
        break;
      case "listItem": {
        const marker = MARKER.exec(source.slice(start, start + 11))?.[0];
        if (marker !== undefined) {
          const after = start + marker.length;
          const box = TASK.exec(source.slice(after, end + 1));
          const bullet = marker.length === 1;
          if (box?.[1] === undefined) {
            add(start, after, bullet ? INK.bullet | INK.hidden : INK.faint);
          } else {
            const at = after + box[0].length - 3;
            add(start, after, bullet ? INK.hidden : INK.faint);
            add(at, at + 3, INK.hidden | INK.box);
            if (box[1] !== "[ ]") {
              add(at, at + 3, INK.done);
            }
          }
        }
        break;
      }
      case "text":
      case "html":
      case "image":
        return;
    }
    if ("children" in node) {
      for (const child of node.children) {
        walk(child, top && node.type === "root");
      }
    }
  };
  const read =
    text.length <= MAX_READ && MARKS.test(source) && !DEEP.test(source);
  if (read) {
    walk(fromMarkdown(source, MARKDOWN), true);
  }

  for (const line of read ? lines : []) {
    const empty = line.code
      ? null
      : EMPTY_ITEM.exec(source.slice(line.start, line.end));
    if (empty !== null) {
      const at = line.start + (empty[1]?.length ?? 0);
      const marker = empty[2] ?? "";
      add(
        at,
        at + marker.length,
        marker.length === 1 ? INK.bullet | INK.hidden : INK.faint,
      );
    }
  }
  const formatted =
    ink.some((bits) => bits !== 0) ||
    lines.some(({ code, quote }) => code || quote);
  for (const { start, end } of mentions) {
    ink.fill(INK.mention, start, end);
  }
  if (composing !== null) {
    add(composing.start, composing.end, INK.composing);
  }
  return { lines, ink, formatted };
}
