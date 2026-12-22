import { describe, expect, it } from "vitest";

import { blockquote, format, type Draft, type Format } from "./format";

/** `text` with the selection between the first two `|`, or at a single one. */
function draft(marked: string): Draft {
  const start = marked.indexOf("|");
  const close = marked.indexOf("|", start + 1);
  const end = close === -1 ? start : close - 1;
  return { text: marked.replaceAll("|", ""), start, end };
}

/** The result with its selection marked the same way. */
function marked(kind: Format, before: string): string {
  const { text, start, end } = format(draft(before), kind);
  return start === end
    ? `${text.slice(0, start)}|${text.slice(start)}`
    : `${text.slice(0, start)}|${text.slice(start, end)}|${text.slice(end)}`;
}

describe("format", () => {
  it.each<[Format, string, string]>([
    ["bold", "say |hello| now", "say **|hello|** now"],
    ["italic", "say |hello| now", "say *|hello|* now"],
    ["strikethrough", "say |hello| now", "say ~~|hello|~~ now"],
    ["code", "say |hello| now", "say `|hello|` now"],
  ])(
    "wraps the selection in %s and keeps it selected",
    (kind, before, after) => {
      expect(marked(kind, before)).toBe(after);
    },
  );

  it("keeps selected spaces outside the markers", () => {
    expect(marked("bold", "say| hello |now")).toBe("say **|hello|** now");
  });

  it.each([
    ["the markers selected", "say |**hello**| now"],
    ["only the text selected", "say **|hello|** now"],
  ])("removes bold with %s", (_, before) => {
    expect(marked("bold", before)).toBe("say |hello| now");
  });

  it("tells italic from bold, which share the asterisk", () => {
    expect(marked("italic", "**|hello|**")).toBe("***|hello|***");
    expect(marked("bold", "***|hello|***")).toBe("*|hello|*");
    expect(marked("italic", "***|hello|***")).toBe("**|hello|**");
  });

  it("puts a pair at the caret, and removes it while still empty", () => {
    expect(marked("bold", "say |")).toBe("say **|**");
    expect(marked("bold", "say **|**")).toBe("say |");
    expect(marked("code", "|")).toBe("`|`");
  });

  it("steps over the closing marker after typed text", () => {
    expect(marked("bold", "**hi|** there")).toBe("**hi**| there");
    expect(marked("italic", "*hi|*")).toBe("*hi*|");
  });

  it("formats each selected line apart, after its block markers", () => {
    expect(marked("bold", "|one\n\ntwo|")).toBe("**|one**\n\n**two|**");
    expect(marked("italic", "|> one\n- two\n1. three|")).toBe(
      "> *|one*\n- *two*\n1. *three|*",
    );
  });

  it("only removes a format that every selected line has", () => {
    expect(marked("bold", "|**one**\ntwo|")).toBe("|**one**\n**two|**");
    expect(marked("bold", "|**one**\n**two**|")).toBe("|one\ntwo|");
  });

  it("quotes every line the selection touches", () => {
    expect(marked("quote", "|one\ntwo|")).toBe("|> one\n> two|");
    expect(marked("quote", "o|ne\n\nt|wo")).toBe("> o|ne\n>\n> t|wo");
  });

  it("unquotes lines that are all quoted", () => {
    expect(marked("quote", "|> one\n>\n> two|")).toBe("|one\n\ntwo|");
    expect(marked("quote", "> on|e")).toBe("on|e");
  });

  it("starts a quote at the caret on an empty line", () => {
    expect(marked("quote", "|")).toBe("> |");
    expect(marked("quote", "one\n|")).toBe("one\n> |");
    expect(marked("quote", "|\none")).toBe("> |\n\none");
  });

  it("keeps the next line out of the quote with a blank line", () => {
    expect(marked("quote", "|one\ntwo")).toBe("> |one\n\ntwo");
    expect(marked("quote", "|one|\n\ntwo")).toBe("|> one|\n\ntwo");
  });
});

describe("blockquote", () => {
  it("quotes every line and ends with a blank line for the reply", () => {
    expect(blockquote("one\ntwo")).toBe("> one\n> two\n\n");
  });
});
