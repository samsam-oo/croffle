/**
 * Markdown formatting of a draft: bold `**`, italic `*`, strikethrough `~~`,
 * inline code `` ` ``, and quote `> `. Pure functions over the text and its
 * selection, so the message field can apply them and keep the caret.
 */

/** Text and the selected range in it, as the message field holds them. */
export interface Draft {
  readonly text: string;
  readonly start: number;
  readonly end: number;
}

export type InlineFormat = "bold" | "italic" | "strikethrough" | "code";
export type Format = InlineFormat | "quote";

interface Marker {
  readonly char: string;
  readonly size: number;
  /** Whether a run of `char` this long on both sides carries the format. */
  readonly on: (run: number) => boolean;
}

/** Bold and italic share `*`: an odd run is italic, two or more are bold. */
const MARKERS: Record<InlineFormat, Marker> = {
  bold: { char: "*", size: 2, on: (run) => run >= 2 },
  italic: { char: "*", size: 1, on: (run) => run % 2 === 1 },
  strikethrough: { char: "~", size: 2, on: (run) => run >= 2 },
  code: { char: "`", size: 1, on: (run) => run >= 1 },
};

/** One replacement, at an offset of the original text. */
interface Edit {
  readonly at: number;
  readonly remove: number;
  readonly insert: string;
}

/** `edits` applied to `text`; they are in order and do not overlap. */
function apply(text: string, edits: readonly Edit[]): string {
  let out = "";
  let last = 0;
  for (const { at, remove, insert } of edits) {
    out += text.slice(last, at) + insert;
    last = at + remove;
  }
  return out + text.slice(last);
}

/**
 * Where `position` lands after `edits`. With `after`, it moves behind text
 * inserted right at it; without, it stays in front.
 */
function moved(
  position: number,
  edits: readonly Edit[],
  after: boolean,
): number {
  let shift = 0;
  for (const { at, remove, insert } of edits) {
    if (at > position || (at === position && (remove > 0 || !after))) {
      break;
    }
    if (at + remove > position) {
      return at + shift + (after ? insert.length : 0);
    }
    shift += insert.length - remove;
  }
  return position + shift;
}

function lineStart(text: string, position: number): number {
  // lastIndexOf clamps a negative start to 0, which finds a leading newline.
  return position === 0 ? 0 : text.lastIndexOf("\n", position - 1) + 1;
}

function lineEnd(text: string, position: number): number {
  const end = text.indexOf("\n", position);
  return end === -1 ? text.length : end;
}

/** How many `char` follow `from` (step 1) or precede it (step -1), up to `limit`. */
function run(
  text: string,
  from: number,
  step: 1 | -1,
  char: string,
  limit: number,
): number {
  let count = 0;
  let at = step === 1 ? from : from - 1;
  while ((step === 1 ? at < limit : at >= limit) && text[at] === char) {
    count += 1;
    at += step;
  }
  return count;
}

const SPACE = /\s/u;

/** Indent, quote markers, and a list or heading marker that open a line. */
const BLOCK_PREFIX =
  /^[ \t]*(?:>[ \t]?)*(?:(?:[-*+]|\d{1,9}[.)]|#{1,6})[ \t]+)?/u;

interface Span {
  readonly from: number;
  readonly to: number;
}

/**
 * The selected text of each line, without surrounding spaces and, where the
 * selection starts the line, without its block markers: emphasis cannot
 * span a paragraph break, and markers next to spaces do not count.
 */
function spans(text: string, start: number, end: number): Span[] {
  const found: Span[] = [];
  let at = start;
  for (;;) {
    const stop = Math.min(lineEnd(text, at), end);
    let from = at;
    let to = stop;
    if (at === lineStart(text, at)) {
      from += BLOCK_PREFIX.exec(text.slice(at, stop))?.[0].length ?? 0;
    }
    while (from < to && SPACE.test(text.charAt(from))) {
      from += 1;
    }
    while (to > from && SPACE.test(text.charAt(to - 1))) {
      to -= 1;
    }
    if (from < to) {
      found.push({ from, to });
    }
    if (stop >= end) {
      return found;
    }
    at = stop + 1;
  }
}

/** The span's content once formatted, and the edits that remove its markers, or null. */
function formatted(
  text: string,
  { from, to }: Span,
  { char, size, on }: Marker,
): { readonly content: Span; readonly edits: readonly Edit[] } | null {
  const lead = run(text, from, 1, char, to);
  const trail = run(text, to, -1, char, from);
  if (lead < to - from && on(Math.min(lead, trail))) {
    return {
      content: { from: from + size, to: to - size },
      edits: [
        { at: from, remove: size, insert: "" },
        { at: to - size, remove: size, insert: "" },
      ],
    };
  }
  const before = run(text, from, -1, char, lineStart(text, from));
  const after = run(text, to, 1, char, lineEnd(text, to));
  if (on(Math.min(before, after))) {
    return {
      content: { from, to },
      edits: [
        { at: from - size, remove: size, insert: "" },
        { at: to, remove: size, insert: "" },
      ],
    };
  }
  return null;
}

/**
 * At a caret: an empty pair of markers around it is removed, a closing
 * marker right after typed text is stepped over, and otherwise a pair is
 * inserted with the caret between them.
 */
function atCaret(text: string, caret: number, marker: Marker): Draft {
  const { char, size, on } = marker;
  const pair = char.repeat(size);
  const before = run(text, caret, -1, char, lineStart(text, caret));
  const after = run(text, caret, 1, char, lineEnd(text, caret));
  if (on(Math.min(before, after))) {
    const at = caret - size;
    return {
      text: apply(text, [{ at, remove: size * 2, insert: "" }]),
      start: at,
      end: at,
    };
  }
  const previous = text.charAt(caret - 1);
  if (
    before === 0 &&
    on(after) &&
    previous !== "" &&
    !SPACE.test(previous) &&
    text.lastIndexOf(pair, caret - 1) >= lineStart(text, caret)
  ) {
    return { text, start: caret + size, end: caret + size };
  }
  return {
    text: apply(text, [{ at: caret, remove: 0, insert: pair + pair }]),
    start: caret + size,
    end: caret + size,
  };
}

/**
 * Wraps the selection in `marker`, line by line, or removes it where every
 * selected line already has it. Selected spaces stay outside the markers,
 * and the selection keeps the same text.
 */
function inline(draft: Draft, marker: Marker): Draft {
  const { text, start, end } = draft;
  const parts = spans(text, start, end);
  const first = parts[0];
  const last = parts.at(-1);
  if (start === end || first === undefined || last === undefined) {
    return atCaret(text, end, marker);
  }
  const states = parts.map((part) => formatted(text, part, marker));
  const removals = states.filter((state) => state !== null);
  const off = removals.length === parts.length;
  const pair = marker.char.repeat(marker.size);
  // Spans come in order, so their edits do too.
  const edits: readonly Edit[] = off
    ? removals.flatMap((state) => state.edits)
    : parts.flatMap((part, index) =>
        states[index] === null
          ? [
              { at: part.from, remove: 0, insert: pair },
              { at: part.to, remove: 0, insert: pair },
            ]
          : [],
      );
  const head = off ? (removals[0]?.content ?? first) : first;
  const tail = off ? (removals.at(-1)?.content ?? last) : last;
  return {
    text: apply(text, edits),
    start: moved(head.from, edits, true),
    end: moved(tail.to, edits, false),
  };
}

/** A line that a `>` opens, after at most three spaces. */
const QUOTED = /^ {0,3}>/u;
const QUOTE_MARKER = /^ {0,3}> ?/u;

/**
 * Quotes every line the selection touches, or unquotes them where every
 * non-blank one is quoted already. A line that follows the quote gets a
 * blank line before it, so Markdown does not continue the quote into it.
 */
function quote({ text, start, end }: Draft): Draft {
  const first = lineStart(text, start);
  const stop = lineEnd(
    text,
    end > start && end === lineStart(text, end) ? end - 1 : end,
  );
  const lines: Span[] = [];
  for (let at = first; at <= stop; at = lineEnd(text, at) + 1) {
    lines.push({ from: at, to: lineEnd(text, at) });
  }
  const filled = lines.filter(
    ({ from, to }) => text.slice(from, to).trim() !== "",
  );
  const off =
    filled.length > 0 &&
    filled.every(({ from, to }) => QUOTED.test(text.slice(from, to)));
  const edits: Edit[] = [];
  for (const { from, to } of lines) {
    const line = text.slice(from, to);
    if (off) {
      const found = QUOTE_MARKER.exec(line);
      if (found !== null) {
        const indent = found[0].length - found[0].trimStart().length;
        edits.push({
          at: from + indent,
          remove: found[0].length - indent,
          insert: "",
        });
      }
    } else {
      const blank = line.trim() === "" && lines.length > 1;
      edits.push({ at: from, remove: 0, insert: blank ? ">" : "> " });
    }
  }
  const caret = start === end;
  const selection = {
    start: moved(start, edits, caret),
    end: moved(end, edits, caret),
  };
  // After the selection, so it moves no part of it.
  if (!off && stop < text.length) {
    const next = text.slice(stop + 1, lineEnd(text, stop + 1));
    if (next.trim() !== "" && !QUOTED.test(next)) {
      edits.push({ at: stop, remove: 0, insert: "\n" });
    }
  }
  return { text: apply(text, edits), ...selection };
}

/** `draft` with `kind` toggled on its selection. */
export function format(draft: Draft, kind: Format): Draft {
  return kind === "quote" ? quote(draft) : inline(draft, MARKERS[kind]);
}

/**
 * `text` as a Markdown quote for a reply: each line behind `> `, then a
 * blank line, so the reply typed after it does not join the quote.
 */
export function blockquote(text: string): string {
  return `> ${text.replaceAll("\n", "\n> ")}\n\n`;
}
