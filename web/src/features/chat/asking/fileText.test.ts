import { describe, expect, it } from "vitest";

import { ONE_CELL, SHEET_NS, workbook, zip } from "../../../test/workbook";
import { MAX_FILE_BYTES, readFile } from "./fileText";

const file = (content: BlobPart, name: string) => new File([content], name);

describe("readFile", () => {
  it("reads UTF-8 text and drops its byte order mark", async () => {
    expect(await readFile(file("\uFEFF이름,수\n", "목록.csv"))).toEqual({
      name: "목록.csv",
      content: "이름,수\n",
    });
  });

  it("counts the limit in bytes of UTF-8, not characters", async () => {
    const fits = "é".repeat(MAX_FILE_BYTES / 2);
    expect(await readFile(file(fits, "a.txt"))).toMatchObject({
      content: fits,
    });
    expect(await readFile(file(`${fits}a`, "a.txt"))).toContain("16 KB");
  });

  it.each<[string, BlobPart, RegExp]>([
    ["text that is not UTF-8", Uint8Array.of(0xb0, 0xa1), /only text/iu],
    ["binary data", "a\0b", /only text/iu],
    ["nothing", " \n", /empty/u],
    [
      "an old or protected workbook",
      Uint8Array.of(0xd0, 0xcf, 0x11, 0xe0, 1),
      /password/u,
    ],
    ["another archive", zip({ "a.txt": "a" }), /could not be read/u],
    [
      "an archive cut short",
      workbook([{ name: "A", rows: ONE_CELL }]).slice(0, 200),
      /could not be read/u,
    ],
  ])("refuses %s", async (_, content, problem) => {
    expect(await readFile(file(content, "data.xlsx"))).toMatch(problem);
  });

  it("reads a workbook as CSV with the values Excel shows", async () => {
    const bytes = workbook([
      {
        name: "Data",
        rows: `
          <row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c></row>
          <row r="2"><c r="A2"/></row>
          <row r="3">
            <c r="A3" s="1"><v>45292</v></c>
            <c r="B3" s="1"><v>45292.75</v></c>
            <c r="C3" s="2"><v>1.5</v></c>
            <c r="D3" s="3"><v>2.5</v></c>
            <c r="E3"><f>0.1+0.2</f><v>0.30000000000000004</v></c>
            <c r="F3" t="b"><v>1</v></c>
            <c r="G3"><f>NOW()</f></c>
            <c r="H3" t="inlineStr"><is><t>in</t></is></c>
          </row>`,
      },
    ]);
    expect(await readFile(file(bytes, "Q1.xlsx"))).toEqual({
      name: "Q1.csv",
      content:
        'Name,,"Kim, ""J"""\n' +
        "2024-01-01,2024-01-01 18:00:00,36:00:00,2.5,0.3,TRUE,=NOW(),in\n",
    });
  });

  it("names several sheets and leaves hidden ones out", async () => {
    const bytes = workbook([
      { name: "One", rows: ONE_CELL },
      { name: "Salaries", rows: ONE_CELL, state: "hidden" },
      { name: "Two", rows: ONE_CELL },
    ]);
    expect(await readFile(file(bytes, "a.xlsx"))).toMatchObject({
      content: "Sheet: One\n1\n\nSheet: Two\n1\n",
    });
  });

  it("stops unpacking what expands beyond its bound", async () => {
    const bytes = workbook([{ name: "A", rows: ONE_CELL }], {
      "xl/sharedStrings.xml": " ".repeat(9 * 1024 * 1024),
    });
    expect(bytes.length).toBeLessThan(64 * 1024);
    expect(await readFile(file(bytes, "a.xlsx"))).toMatch(/too large/u);
  });

  it("refuses a workbook with entities of its own", async () => {
    const bytes = workbook([{ name: "A", rows: ONE_CELL }], {
      "xl/sharedStrings.xml": `<!DOCTYPE sst [<!ENTITY a "aaaa">]><sst xmlns="${SHEET_NS}"><si><t>&a;</t></si></sst>`,
    });
    expect(await readFile(file(bytes, "a.xlsx"))).toMatch(/could not be read/u);
  });

  it("reads past a format of unclosed brackets at once", async () => {
    const bytes = workbook([{ name: "A", rows: ONE_CELL }], {
      "xl/styles.xml": `<styleSheet xmlns="${SHEET_NS}"><numFmts><numFmt numFmtId="164" formatCode="${"[".repeat(400_000)}"/></numFmts></styleSheet>`,
    });
    expect(await readFile(file(bytes, "a.xlsx"))).toMatchObject({
      content: "1\n",
    });
  });
});
