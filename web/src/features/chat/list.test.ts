import { describe, expect, it } from "vitest";

import type { Draft } from "./format";
import { continueLine, shiftItems } from "./list";

/** `text` with the selection between the first two `|`, or at a single one. */
function draft(marked: string): Draft {
  const start = marked.indexOf("|");
  const close = marked.indexOf("|", start + 1);
  const end = close === -1 ? start : close - 1;
  return { text: marked.replaceAll("|", ""), start, end };
}

/** The result with its selection marked the same way. */
function marked(next: Draft | null): string | null {
  if (next === null) {
    return null;
  }
  const { text, start, end } = next;
  return start === end
    ? `${text.slice(0, start)}|${text.slice(start)}`
    : `${text.slice(0, start)}|${text.slice(start, end)}|${text.slice(end)}`;
}

describe("continueLine", () => {
  it.each([
    ["a bullet", "- 하나|", "- 하나\n- |"],
    ["the text after the caret", "* one|two", "* one\n* |two"],
    ["the next number", "9. nine|", "9. nine\n10. |"],
    ["an open task", "- [x] done|", "- [x] done\n- [ ] |"],
    ["the depth", "- a\n  - b|", "- a\n  - b\n  - |"],
    ["a quote", "> said|", "> said\n> |"],
    ["a list in a quote", "> 1. a|", "> 1. a\n> 2. |"],
  ])("goes on with %s", (_, before, after) => {
    expect(marked(continueLine(draft(before)))).toBe(after);
  });

  it.each([
    ["the list, apart from what follows", "- a\n- |", "- a\n\n|"],
    ["a nested list first", "1. a\n   1. b\n   2. |", "1. a\n   1. b\n2. |"],
    ["an open task", "- [ ] a\n- [ ] |", "- [ ] a\n\n|"],
    ["the only item", "할 일:\n- |", "할 일:\n|"],
    ["a quote", "> a\n> |", "> a\n\n|"],
    ["a list in a quote", "> - a\n> - |", "> - a\n>\n> |"],
  ])("ends %s", (_, before, after) => {
    expect(marked(continueLine(draft(before)))).toBe(after);
  });

  it.each([
    ["plain text", "hello|"],
    ["before an item's text", "-| a"],
    ["a negative number", "-5|"],
    ["a rule", "- - -|"],
    ["bold", "**a**|"],
    ["a year", "2026. 12. 30.|"],
    ["a code block", "```\n- a|\n```"],
    ["a command", "/write notes.md\n- a|"],
  ])("leaves the line break in %s alone", (_, before) => {
    expect(continueLine(draft(before))).toBeNull();
  });
});

describe("shiftItems", () => {
  it.each([
    ["under the one before", "- a\n- b|", "- a\n  - b|"],
    ["past deeper ones", "- a\n  - b\n- c|", "- a\n  - b\n  - c|"],
    ["with a number of its own", "1. a\n2. b|", "1. a\n   1. b|"],
    [
      "after the numbers there",
      "1. a\n   1. b\n2. c|",
      "1. a\n   1. b\n   2. c|",
    ],
    ["and the whole selection", "- a\n- |b\n- c|", "- a\n  - |b\n  - c|"],
    ["in a quote", "> - a\n> - b|", "> - a\n>   - b|"],
  ])("moves an item in, %s", (_, before, after) => {
    expect(marked(shiftItems(draft(before), 1))).toBe(after);
  });

  it.each([
    ["beside the one it is in", "- a\n  - b|", "- a\n- b|"],
    ["with the next number", "1. a\n   1. b|", "1. a\n2. b|"],
    ["with the caret before it", "- a\n |  - b", "- a\n|- b"],
  ])("moves an item out, %s", (_, before, after) => {
    expect(marked(shiftItems(draft(before), -1))).toBe(after);
  });

  it("keeps the key where an item is as deep as it can be", () => {
    const deep = draft("- a\n  - b|");
    expect(shiftItems(deep, 1)).toBe(deep);
  });

  it.each<[string, string, 1 | -1]>([
    ["the first item", "- a|", 1],
    ["the top level", "- a\n- b|", -1],
    ["plain text", "hello|", 1],
    ["code", "```\n- a\n- b|", 1],
  ])("leaves Tab on %s alone", (_, before, by) => {
    expect(shiftItems(draft(before), by)).toBeNull();
  });
});
