/** Small Excel files for tests, made here from nothing. */
import { deflateRawSync } from "node:zlib";

export const SHEET_NS =
  "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS_NS =
  "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE_NS =
  "http://schemas.openxmlformats.org/package/2006/relationships";

/** A ZIP archive of `parts`, deflated, as Excel writes one. */
export function zip(
  parts: Readonly<Record<string, string>>,
): Uint8Array<ArrayBuffer> {
  const local: Buffer[] = [];
  const entries: Buffer[] = [];
  let offset = 0;
  for (const [name, text] of Object.entries(parts)) {
    const packed = deflateRawSync(text);
    const title = Buffer.from(name);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(8, 8);
    head.writeUInt32LE(packed.length, 18);
    head.writeUInt16LE(title.length, 26);
    const entry = Buffer.alloc(46);
    entry.writeUInt32LE(0x02014b50, 0);
    entry.writeUInt16LE(8, 10);
    entry.writeUInt32LE(packed.length, 20);
    entry.writeUInt16LE(title.length, 28);
    entry.writeUInt32LE(offset, 42);
    local.push(head, title, packed);
    entries.push(entry, title);
    offset += head.length + title.length + packed.length;
  }
  const directory = Buffer.concat(entries);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(Object.keys(parts).length, 8);
  end.writeUInt16LE(Object.keys(parts).length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Uint8Array.from(Buffer.concat([...local, directory, end]));
}

interface Sheet {
  readonly name: string;
  readonly rows: string;
  readonly state?: string;
}

export function workbook(
  sheets: readonly Sheet[],
  more: Readonly<Record<string, string>> = {},
): Uint8Array<ArrayBuffer> {
  const relation = (id: string, type: string, target: string) =>
    `<Relationship Id="${id}" Type="${RELATIONS_NS}/${type}" Target="${target}"/>`;
  return zip({
    "_rels/.rels": `<Relationships xmlns="${PACKAGE_NS}">${relation("rId1", "officeDocument", "xl/workbook.xml")}</Relationships>`,
    "xl/workbook.xml": `<workbook xmlns="${SHEET_NS}" xmlns:r="${RELATIONS_NS}"><sheets>${sheets
      .map(
        ({ name, state = "visible" }, index) =>
          `<sheet name="${name}" sheetId="${String(index + 1)}" state="${state}" r:id="s${String(index)}"/>`,
      )
      .join("")}</sheets></workbook>`,
    "xl/_rels/workbook.xml.rels": `<Relationships xmlns="${PACKAGE_NS}">${sheets
      .map((_, index) =>
        relation(
          `s${String(index)}`,
          "worksheet",
          `worksheets/sheet${String(index)}.xml`,
        ),
      )
      .join(
        "",
      )}${relation("strings", "sharedStrings", "/xl/sharedStrings.xml")}${relation("styles", "styles", "styles.xml")}</Relationships>`,
    ...Object.fromEntries(
      sheets.map(({ rows }, index) => [
        `xl/worksheets/sheet${String(index)}.xml`,
        `<worksheet xmlns="${SHEET_NS}"><sheetData>${rows}</sheetData></worksheet>`,
      ]),
    ),
    "xl/sharedStrings.xml": `<sst xmlns="${SHEET_NS}"><si><t>Name</t></si><si><r><t>Kim, </t></r><r><t>"J"</t></r><rPh sb="0" eb="1"><t>reading</t></rPh></si></sst>`,
    "xl/styles.xml": `<styleSheet xmlns="${SHEET_NS}"><numFmts><numFmt numFmtId="164" formatCode="[h]:mm"/><numFmt numFmtId="165" formatCode="0.0&quot; days&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/><xf numFmtId="165"/></cellXfs></styleSheet>`,
    ...more,
  });
}

/** The row of a sheet with only the number 1. */
export const ONE_CELL = '<row r="1"><c r="A1"><v>1</v></c></row>';
