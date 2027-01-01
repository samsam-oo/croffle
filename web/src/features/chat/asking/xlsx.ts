/**
 * The cells of an Excel workbook (.xlsx) as CSV text, read on this device
 * only. It is a ZIP archive of XML parts. Nothing in it runs or loads
 * anything: formulas give the value Excel stored last, and links, macros, and
 * pictures are never looked at. Sheets the user hid are left out. How much is
 * unpacked is bounded, whatever sizes the archive claims, and a sheet is
 * unpacked only as far as its text is wanted.
 */
import type { PlainKey } from "../../../i18n";
import { type XmlHandler, XmlLengthError, XmlReader } from "./xml";

/** Largest workbook of an answer, in bytes. */
export const MAX_XLSX_BYTES = 2 * 1024 * 1024;
/** Most bytes unpacked from a workbook of an answer. */
const MAX_UNPACKED = 8 * 1024 * 1024;
const MAX_PARTS = 2000;
/** Columns of a sheet, up to XFD. */
const MAX_COLUMNS = 16_384;

const END_OF_DIRECTORY = 0x06054b50;
const DIRECTORY_ENTRY = 0x02014b50;
const LOCAL_ENTRY = 0x04034b50;
const END_BYTES = 22;
const MAX_COMMENT = 0xffff;
const DAY_SECONDS = 86_400;

/**
 * A workbook that cannot be used; `problem` tells the user why. A key, as a
 * worker does not know the language of the app.
 */
export class WorkbookError extends Error {
  readonly problem: PlainKey;

  constructor(problem: PlainKey) {
    super(problem);
    this.problem = problem;
  }
}

/** An archive that is no workbook at all, such as a Word document. */
export class NoWorkbookError extends WorkbookError {}

const DAMAGED = "chatAsking.file.damaged";
const TOO_COMPLEX = "chatAsking.file.tooComplex";

type Bytes = Uint8Array<ArrayBuffer>;

interface Part {
  readonly offset: number;
  readonly size: number;
  readonly deflated: boolean;
}

/** The parts of the archive by lowercase name, as its directory lists them. */
function directory(bytes: Bytes): ReadonlyMap<string, Part> {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let end = bytes.length - END_BYTES;
  const first = Math.max(0, end - MAX_COMMENT);
  while (end >= first && view.getUint32(end, true) !== END_OF_DIRECTORY) {
    end -= 1;
  }
  if (end < first) throw new WorkbookError(DAMAGED);
  const count = view.getUint16(end + 10, true);
  if (count > MAX_PARTS) throw new WorkbookError(TOO_COMPLEX);
  const names = new TextDecoder();
  const parts = new Map<string, Part>();
  let at = view.getUint32(end + 16, true);
  for (let index = 0; index < count; index += 1) {
    if (view.getUint32(at, true) !== DIRECTORY_ENTRY) {
      throw new WorkbookError(DAMAGED);
    }
    const method = view.getUint16(at + 10, true);
    const nameLength = view.getUint16(at + 28, true);
    const name = names.decode(bytes.subarray(at + 46, at + 46 + nameLength));
    // Encrypted, or packed in a way that Excel does not use.
    if ((view.getUint16(at + 8, true) & 1) === 1 || ![0, 8].includes(method)) {
      throw new WorkbookError(DAMAGED);
    }
    parts.set(name.toLowerCase(), {
      offset: view.getUint32(at + 42, true),
      size: view.getUint32(at + 20, true),
      deflated: method === 8,
    });
    at +=
      46 +
      nameLength +
      view.getUint16(at + 30, true) +
      view.getUint16(at + 32, true);
  }
  return parts;
}

/** Reads the XML parts of an archive within one budget for all of them. */
class Package {
  readonly #bytes: Bytes;
  readonly #parts: ReadonlyMap<string, Part>;
  #left: number;

  constructor(bytes: Bytes, budget: number) {
    this.#bytes = bytes;
    this.#parts = directory(bytes);
    this.#left = budget;
  }

  /**
   * Reads the part `name` into `handler`, until `enough` if given; false when
   * there is no such part.
   */
  async read(
    name: string,
    handler: XmlHandler,
    enough: () => boolean = () => false,
  ): Promise<boolean> {
    const part = this.#parts.get(name.toLowerCase());
    if (part === undefined) return false;
    const xml = new XmlReader(handler);
    for await (const text of this.#text(part)) {
      xml.push(text);
      if (enough()) return true;
    }
    xml.end();
    return true;
  }

  async *#text({ offset, size, deflated }: Part): AsyncGenerator<string> {
    const bytes = this.#bytes;
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
    if (view.getUint32(offset, true) !== LOCAL_ENTRY) {
      throw new WorkbookError(DAMAGED);
    }
    const start =
      offset +
      30 +
      view.getUint16(offset + 26, true) +
      view.getUint16(offset + 28, true);
    if (start + size > bytes.length) throw new WorkbookError(DAMAGED);
    const packed = bytes.subarray(start, start + size);
    const decoder = new TextDecoder("utf-8", { fatal: true });
    if (!deflated) {
      this.#take(size);
      yield decoder.decode(packed);
      return;
    }
    const stream = new DecompressionStream("deflate-raw");
    const writer = stream.writable.getWriter();
    // A failure to unpack also rejects the reads below.
    writer.write(packed).catch(() => undefined);
    writer.close().catch(() => undefined);
    const reader = stream.readable.getReader();
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) {
          yield decoder.decode();
          return;
        }
        this.#take(value.length);
        yield decoder.decode(value, { stream: true });
      }
    } finally {
      // Stops unpacking when there is enough or the budget ran out.
      reader.cancel().catch(() => undefined);
    }
  }

  #take(size: number): void {
    this.#left -= size;
    if (this.#left < 0) throw new WorkbookError(TOO_COMPLEX);
  }
}

interface Relation {
  readonly type: string;
  readonly target: string;
}

/** What the part `source` refers to within the archive, by relation ID. */
async function relations(
  file: Package,
  source: string,
): Promise<ReadonlyMap<string, Relation>> {
  const slash = source.lastIndexOf("/") + 1;
  const found = new Map<string, Relation>();
  await file.read(
    `${source.slice(0, slash)}_rels/${source.slice(slash)}.rels`,
    {
      open: (name, attributes) => {
        if (name !== "Relationship") return;
        const each = attributes();
        if (each.get("TargetMode") === "External") return;
        const { pathname } = new URL(
          each.get("Target") ?? "",
          `file:///${source}`,
        );
        found.set(each.get("Id") ?? "", {
          type: (each.get("Type") ?? "").split("/").at(-1) ?? "",
          target: decodeURIComponent(pathname.slice(1)),
        });
      },
    },
  );
  return found;
}

/**
 * Collects the text of string items, without the readings above East Asian
 * text.
 */
class RichText {
  #text = "";
  #reading = false;
  #within = false;

  open(name: string): void {
    if (name === "rPh") this.#reading = true;
    else if (name === "t") this.#within = !this.#reading;
  }

  close(name: string): void {
    if (name === "rPh") this.#reading = false;
    else if (name === "t") this.#within = false;
  }

  add(text: string): void {
    if (this.#within) this.#text += text;
  }

  take(): string {
    const text = this.#text;
    this.#text = "";
    return text;
  }
}

/** The shared strings of the workbook, in order. */
async function sharedStrings(
  file: Package,
  part: string,
): Promise<readonly string[]> {
  const strings: string[] = [];
  const item = new RichText();
  await file.read(part, {
    open: (name) => {
      item.open(name);
    },
    text: (text) => {
      item.add(text);
    },
    close: (name) => {
      item.close(name);
      if (name === "si") strings.push(item.take());
    },
  });
  return strings;
}

/** How a number format shows its number, if not as one. */
type Moment = "date" | "elapsed" | null;

function builtinFormat(id: number): Moment {
  if (id === 46) return "elapsed";
  return (id >= 14 && id <= 22) ||
    (id >= 27 && id <= 36) ||
    id === 45 ||
    id === 47 ||
    (id >= 50 && id <= 58)
    ? "date"
    : null;
}

function customFormat(code: string): Moment {
  // Quoted, escaped, and padding characters are shown, not filled in.
  const plain = code.replace(/"[^"]*"|\\.|[_*]./gu, "");
  if (/\[(?:h+|m+|s+)\]/iu.test(plain)) return "elapsed";
  return /[dhmsy]/iu.test(plain.replace(/\[[^\][]*\]/gu, "")) ? "date" : null;
}

/** The format of each cell style, by its index. */
async function formats(
  file: Package,
  part: string,
): Promise<readonly Moment[]> {
  const custom = new Map<string, Moment>();
  const styles: string[] = [];
  let cells = false;
  await file.read(part, {
    open: (name, attributes) => {
      if (name === "cellXfs") {
        cells = true;
      } else if (name === "numFmt") {
        const format = attributes();
        custom.set(
          format.get("numFmtId") ?? "",
          customFormat(format.get("formatCode") ?? ""),
        );
      } else if (name === "xf" && cells) {
        styles.push(attributes().get("numFmtId") ?? "0");
      }
    },
    close: (name) => {
      if (name === "cellXfs") cells = false;
    },
  });
  return styles.map((id) => custom.get(id) ?? builtinFormat(Number(id)));
}

const two = (value: number) => String(value).padStart(2, "0");

/** The day count `serial` as ISO text; days count from 1900 or 1904. */
function moment(serial: number, format: Moment, from1904: boolean): string {
  const seconds = Math.round(serial * DAY_SECONDS);
  if (format === "elapsed") {
    const minutes = Math.floor(seconds / 60);
    return `${String(Math.floor(minutes / 60))}:${two(minutes % 60)}:${two(seconds % 60)}`;
  }
  const days = Math.floor(seconds / DAY_SECONDS);
  // Excel counts a February 29 in 1900, which never was, as day 60.
  const epoch = from1904
    ? Date.UTC(1904, 0, 1)
    : Date.UTC(1899, 11, days < 60 ? 31 : 30);
  const iso = new Date(epoch + seconds * 1000).toISOString();
  const time = iso.slice(11, 19);
  if (days === 0 && !from1904) return time;
  const date = days === 60 && !from1904 ? "1900-02-29" : iso.slice(0, 10);
  return seconds % DAY_SECONDS === 0 ? date : `${date} ${time}`;
}

/** Days up to the end of the year 9999, the last Excel shows. */
const MAX_DAYS = 2_958_466;

function numberText(text: string, format: Moment, from1904: boolean): string {
  const value = Number(text);
  if (text.trim() === "" || !Number.isFinite(value)) return text;
  if (format !== null && value >= 0 && value < MAX_DAYS) {
    return moment(value, format, from1904);
  }
  // Excel keeps 15 digits; the rest is noise such as 0.30000000000000004.
  return String(Number(value.toPrecision(15)));
}

interface Book {
  readonly strings: readonly string[];
  readonly formats: readonly Moment[];
  readonly from1904: boolean;
}

interface Cell {
  readonly column: number;
  readonly type: string | undefined;
  readonly style: number;
  value: string | null;
  formula: string;
}

function cellText(
  { type, style, value, formula }: Cell,
  inline: string,
  book: Book,
): string {
  if (type === "inlineStr") return inline;
  if (value === null) {
    // Never calculated: the formula says more than an empty cell.
    return formula === "" ? "" : `=${formula}`;
  }
  switch (type) {
    case "s":
      return book.strings[Number(value)] ?? "";
    case "b":
      return value === "1" ? "TRUE" : "FALSE";
    case "str":
    case "e":
    case "d":
      return value;
    default:
      return numberText(value, book.formats[style] ?? null, book.from1904);
  }
}

/** The column of a cell reference such as `AB12`, from 0. */
function columnOf(reference: string): number {
  let column = 0;
  for (const letter of /^[A-Z]{1,3}/u.exec(reference)?.[0] ?? "") {
    column = column * 26 + letter.charCodeAt(0) - 64;
  }
  return column - 1;
}

const quoted = (text: string) =>
  /[",\r\n]/u.test(text) ? `"${text.replaceAll('"', '""')}"` : text;

/** The rows of a sheet with anything in them; stops once past `limit`. */
async function sheetCsv(
  file: Package,
  part: string,
  book: Book,
  limit: number,
): Promise<string> {
  let csv = "";
  let line = "";
  /** Columns of the row written so far. */
  let width = 0;
  let next = 0;
  let cell: Cell | null = null;
  /** Which text of the cell comes in. */
  let into: "value" | "formula" | null = null;
  const inline = new RichText();
  // Within a row too: its cells can repeat a long string many times.
  const enough = () => csv.length + line.length > limit;
  const endRow = () => {
    if (width > 0) csv += `${line}\n`;
    line = "";
    width = 0;
    next = 0;
  };
  const found = await file.read(
    part,
    {
      open: (name, attributes) => {
        if (enough()) return;
        if (name === "row") {
          endRow();
        } else if (name === "c") {
          const {
            r: reference,
            t: type,
            s: style,
          } = Object.fromEntries(attributes());
          const column = reference === undefined ? next : columnOf(reference);
          if (column < next || column >= MAX_COLUMNS) {
            throw new WorkbookError(DAMAGED);
          }
          next = column + 1;
          cell = {
            column,
            type,
            style: Number(style ?? 0),
            value: null,
            formula: "",
          };
        } else if (cell !== null) {
          if (name === "v") {
            into = "value";
            cell.value = "";
          } else if (name === "f") {
            into = "formula";
          }
          inline.open(name);
        }
      },
      text: (text) => {
        if (cell === null) return;
        if (into === "value") cell.value = (cell.value ?? "") + text;
        else if (into === "formula") cell.formula += text;
        else inline.add(text);
      },
      close: (name) => {
        inline.close(name);
        if (name === "v" || name === "f") {
          into = null;
        } else if (name === "c" && cell !== null) {
          const { column } = cell;
          const text = cellText(cell, inline.take(), book);
          cell = null;
          if (text !== "") {
            line += ",".repeat(column - Math.max(0, width - 1)) + quoted(text);
            width = column + 1;
          }
        }
      },
    },
    enough,
  );
  if (!found) throw new WorkbookError(DAMAGED);
  endRow();
  return csv;
}

/**
 * The visible sheets of the workbook `bytes` as CSV, each under its name when
 * there are several. The text may end early once it is longer than `limit`,
 * in UTF-16 units. At most `budget` bytes are unpacked. Rejects with a
 * `WorkbookError` for what is no workbook or too large.
 */
export async function workbookText(
  bytes: Bytes,
  limit: number,
  budget = MAX_UNPACKED,
): Promise<string> {
  if (typeof DecompressionStream === "undefined") {
    throw new WorkbookError("chatAsking.file.noExcel");
  }
  try {
    const file = new Package(bytes, budget);
    const main = [...(await relations(file, "")).values()].find(
      ({ type }) => type === "officeDocument",
    )?.target;
    if (main === undefined) throw new NoWorkbookError(DAMAGED);
    const sheets: ReadonlyMap<string, string>[] = [];
    let root: string | null = null;
    let from1904 = false;
    const found = await file.read(main, {
      open: (name, attributes) => {
        root ??= name;
        if (root !== "workbook") throw new NoWorkbookError(DAMAGED);
        if (name === "sheet") {
          sheets.push(attributes());
        } else if (name === "workbookPr") {
          from1904 = ["1", "true"].includes(attributes().get("date1904") ?? "");
        }
      },
    });
    if (!found) throw new WorkbookError(DAMAGED);
    const related = await relations(file, main);
    const partOf = (type: string) =>
      [...related.values()].find((each) => each.type === type)?.target;
    const strings = partOf("sharedStrings");
    const styles = partOf("styles");
    const book: Book = {
      strings: strings === undefined ? [] : await sharedStrings(file, strings),
      formats: styles === undefined ? [] : await formats(file, styles),
      from1904,
    };

    const visible = sheets.flatMap((sheet) => {
      const [, id] =
        [...sheet].find(([name]) => /^[^:]+:id$/u.test(name)) ?? [];
      const part = related.get(id ?? "");
      return part?.type === "worksheet" &&
        (sheet.get("state") ?? "visible") === "visible"
        ? [{ name: sheet.get("name") ?? "", target: part.target }]
        : [];
    });
    const texts: string[] = [];
    let left = limit;
    for (const { name, target } of visible) {
      const csv = await sheetCsv(file, target, book, left);
      if (csv !== "") {
        texts.push(visible.length === 1 ? csv : `Sheet: ${name}\n${csv}`);
        left -= csv.length;
        if (left < 0) break;
      }
    }
    return texts.join("\n");
  } catch (error) {
    // Offsets past the end, bad packing, and bad text all end up here.
    throw error instanceof WorkbookError
      ? error
      : new WorkbookError(
          error instanceof XmlLengthError ? TOO_COMPLEX : DAMAGED,
        );
  }
}
