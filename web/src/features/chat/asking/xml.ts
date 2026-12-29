/**
 * Reads XML piece by piece as it comes in, also outside a page, where there
 * is no `DOMParser`. It holds one tag or text at a time, never the document.
 * What is not well-formed ends it, and so does a document type, whose
 * entities could expand without end.
 */

/** Longest tag or text between two tags, in UTF-16 units. */
const MAX_PIECE = 1024 * 1024;
const MAX_DEPTH = 256;

const OPEN =
  /<([^\s<>/=!?"']+)((?:\s+[^\s<>/="']+\s*=\s*(?:"[^"<]*"|'[^'<]*'))*)\s*(\/?)>/uy;
const CLOSE = /<\/([^\s<>/]+)\s*>/uy;
const ATTRIBUTE = /([^\s=]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/gu;
/** Enough to tell a comment, CDATA, and a document type apart. */
const DECLARATION = 9;

const ENTITIES: Readonly<Record<string, string>> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
};

/** The document is not well-formed, or not one this reads. */
export class XmlError extends Error {}

/** One tag or text of it is too long. */
export class XmlLengthError extends XmlError {}

export interface XmlHandler {
  /** An element begins; names come without a namespace prefix. */
  readonly open: (
    name: string,
    /** Its attributes by name, with their prefixes. */
    attributes: () => ReadonlyMap<string, string>,
  ) => void;
  readonly close?: (name: string) => void;
  /** Text in an element, maybe not all of it at once. */
  readonly text?: (text: string) => void;
}

function local(name: string): string {
  return name.slice(name.indexOf(":") + 1);
}

function entity(name: string | undefined): string {
  const known = name === undefined ? undefined : ENTITIES[name];
  if (known !== undefined) return known;
  const [, hex, decimal] = /^#(?:x([\da-f]+)|(\d+))$/iu.exec(name ?? "") ?? [];
  const point =
    hex === undefined ? Number(decimal ?? "NaN") : Number.parseInt(hex, 16);
  if (!(point > 0 && point <= 0x10ffff && !(point >= 0xd800 && point < 0xe000)))
    throw new XmlError();
  return String.fromCodePoint(point);
}

const lines = (text: string) =>
  text.includes("\r") ? text.replace(/\r\n?/gu, "\n") : text;

const decoded = (text: string) =>
  text.includes("&")
    ? lines(text).replace(/&(?:([^;&]*);)?/gu, (_, name?: string) =>
        entity(name),
      )
    : lines(text);

export class XmlReader {
  readonly #handler: XmlHandler;
  readonly #open: string[] = [];
  #rooted = false;
  /** What came in and is no whole tag or text yet. */
  #rest = "";

  constructor(handler: XmlHandler) {
    this.#handler = handler;
  }

  push(chunk: string): void {
    const input = this.#rest + chunk;
    let at = 0;
    for (;;) {
      const tag = input.indexOf("<", at);
      if (tag === -1) break;
      if (tag > at) this.#text(decoded(input.slice(at, tag)));
      at = tag;
      const end = this.#markup(input, tag);
      if (end === -1) break;
      at = end;
    }
    if (input.length - at > MAX_PIECE) throw new XmlLengthError();
    this.#rest = input.slice(at);
  }

  /** Nothing more comes in: the document must be whole. */
  end(): void {
    if (this.#rest.trim() !== "" || !this.#rooted || this.#open.length > 0) {
      throw new XmlError();
    }
  }

  /** Reads what starts at `at`; its end, or -1 while that is still to come. */
  #markup(input: string, at: number): number {
    if (input.startsWith("<?", at)) return after(input, "?>", at + 2);
    if (input.startsWith("<!", at)) {
      if (input.length - at < DECLARATION) return -1;
      if (input.startsWith("<!--", at)) return after(input, "-->", at + 4);
      if (!input.startsWith("<![CDATA[", at)) throw new XmlError();
      const end = after(input, "]]>", at + DECLARATION);
      if (end !== -1) this.#text(lines(input.slice(at + DECLARATION, end - 3)));
      return end;
    }
    if (input.startsWith("</", at)) {
      CLOSE.lastIndex = at;
      const name = CLOSE.exec(input)?.[1];
      if (name === undefined) return -1;
      if (this.#open.pop() !== name) throw new XmlError();
      this.#handler.close?.(local(name));
      return CLOSE.lastIndex;
    }
    OPEN.lastIndex = at;
    // One that can never match runs into `MAX_PIECE`, or into the end.
    const [, name, attributes = "", empty] = OPEN.exec(input) ?? [];
    if (name === undefined) return -1;
    if (this.#open.length === 0) {
      if (this.#rooted) throw new XmlError();
      this.#rooted = true;
    }
    if (this.#open.length === MAX_DEPTH) throw new XmlError();
    this.#handler.open(
      local(name),
      () =>
        new Map(
          Array.from(
            attributes.matchAll(ATTRIBUTE),
            ([, key = "", double, single = ""]) => [
              key,
              decoded(double ?? single),
            ],
          ),
        ),
    );
    if (empty === "/") this.#handler.close?.(local(name));
    else this.#open.push(name);
    return OPEN.lastIndex;
  }

  #text(text: string): void {
    if (this.#open.length > 0) this.#handler.text?.(text);
    // A byte order mark is gone already, so only blanks may stand outside.
    else if (text.trim() !== "") throw new XmlError();
  }
}

function after(input: string, end: string, from: number): number {
  const at = input.indexOf(end, from);
  return at === -1 ? -1 : at + end.length;
}
