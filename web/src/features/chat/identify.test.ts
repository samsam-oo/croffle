import { beforeEach, describe, expect, it, vi } from "vitest";

import { pdfFile } from "../../test/pdf";
import { ONE_CELL, workbook, zip } from "../../test/workbook";
import { MAX_FILE_TEXT_BYTES } from "../connection";
import { fitsUnchanged } from "./convertImage";
import { cutText, type WorkbookQuestion } from "./extract";
import { type Found, identify } from "./identify";
import { pixelSize } from "./pixelSize";

/** The workbook worker on this thread, which has none. */
class LocalWorker {
  onmessage: ((event: { readonly data: unknown }) => void) | null = null;
  readonly addEventListener = vi.fn();
  readonly terminate = vi.fn();

  postMessage(data: WorkbookQuestion) {
    void import("./workbook.worker").then(() => {
      vi.stubGlobal("postMessage", (answer: unknown) => {
        this.onmessage?.({ data: answer });
      });
      self.onmessage?.(new MessageEvent("message", { data }));
    });
  }
}

beforeEach(() => {
  vi.stubGlobal("Worker", LocalWorker);
});

/** `identify` for an engine that takes files, with a type only if given. */
const find = (content: BlobPart, name: string, type = "") =>
  identify(new File([content], name, { type }), true);

/** The file found, with what was read from it. */
async function read(found: Found | string) {
  if (typeof found === "string" || found.kind !== "file") {
    throw new Error("no file");
  }
  return {
    type: found.file.type,
    ...(await found.extract?.(new AbortController().signal)),
  };
}

/** A PNG that states this size, of `length` bytes. */
function png(width: number, height: number, length = 64) {
  const bytes = new Uint8Array(length);
  bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const view = new DataView(bytes.buffer);
  view.setUint32(16, width);
  view.setUint32(20, height);
  return bytes;
}

/** A JPEG that states this size after a segment with other bytes. */
function jpeg(width: number, height: number) {
  const bytes = Uint8Array.of(
    ...[0xff, 0xd8, 0xff, 0xe1, 0x00, 0x06, 0xff, 0xc0, 0x00, 0x00],
    ...[0xff, 0xc2, 0x00, 0x11, 0x08, 0, 0, 0, 0, 0x03],
  );
  const view = new DataView(bytes.buffer);
  view.setUint16(15, height);
  view.setUint16(17, width);
  return bytes;
}

/** A browser that opens pictures of this size and makes small JPEGs. */
function openPictures(width: number, height: number) {
  const draw = vi.fn<(...at: unknown[]) => void>();
  const fill = vi.fn();
  const context = { fillStyle: "", fillRect: fill, drawImage: draw };
  vi.stubGlobal(
    "createImageBitmap",
    vi.fn(() => Promise.resolve({ width, height, close: vi.fn() })),
  );
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(
    context as unknown as RenderingContext,
  );
  vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation((done) => {
    done(new Blob(["jpeg"], { type: "image/jpeg" }));
  });
  return { draw, fill, context };
}

describe("identify", () => {
  it.each([
    ["a,b\n", "table.csv", "", "csv"],
    ["a,b\n", "export", "text/csv", "csv"],
    ["fn main() {}", "main.rs", "", "text"],
    ["<svg/>", "logo.svg", "image/svg+xml", "text"],
    ["# %PDF-1.7 explained", "notes.md", "", "text"],
  ])("takes %j named %s as text", async (content, name, type, kind) => {
    expect(await find(content, name, type)).toMatchObject({
      kind: "file",
      file: { name, type: kind },
    });
  });

  it("goes by what is in a file, not by its name", async () => {
    expect(await find(pdfFile([[]]), "notes.txt")).toMatchObject({
      file: { type: "pdf" },
    });
    const sheet = workbook([{ name: "A", rows: ONE_CELL }]);
    expect(await read(await find(sheet, "data.pdf"))).toEqual({
      type: "xlsx",
      text: "1\n",
      truncated: false,
    });
  });

  it("makes names the engine takes", async () => {
    const name = `${"가".repeat(200)}/x\n.txt`;
    const found = await find("a", name);
    if (typeof found === "string" || found.kind !== "file") throw new Error();
    expect(Array.from(found.file.name)).toHaveLength(128);
    expect(found.file.name).toMatch(/^가+_x_\.txt$/u);
  });

  it.each<[string, BlobPart, string, RegExp]>([
    ["other binary files", "MZ\0\0", "setup.exe", /^Only images, text, CSV/u],
    [
      "an old Office file",
      Uint8Array.of(0xd0, 0xcf, 0x11, 0xe0),
      "a.xls",
      /password/u,
    ],
    [
      "text in another encoding",
      Uint8Array.of(0xb0, 0xa1),
      "한글.csv",
      /Save it as UTF-8/u,
    ],
    ["a blank file", " \n", "a.txt", /empty/u],
    [
      "too much text",
      "a".repeat(MAX_FILE_TEXT_BYTES + 1),
      "a.log",
      /up to 1 MiB/u,
    ],
  ])("refuses %s", async (_, content, name, problem) => {
    expect(await find(content, name)).toMatch(problem);
  });

  it("says of a Word file what works instead, not that Excel cannot read it", async () => {
    const word = zip({
      "_rels/.rels": `<Relationships><Relationship Id="1" Type="x/officeDocument" Target="word/document.xml"/></Relationships>`,
      "word/document.xml": "<w:document/>",
    });
    await expect(
      find(word, "letter.docx").then((found) => read(found)),
    ).rejects.toThrow(/^Only images, text, CSV/u);
  });

  it("takes only images for an engine from before files", async () => {
    expect(await identify(new File(["a"], "a.txt"), false)).toMatch(
      /^Only images/u,
    );
    expect(await identify(new File([png(1, 1)], "a.txt"), false)).toMatchObject(
      { kind: "image" },
    );
  });
});

describe("identify a workbook", () => {
  it("cuts long text, also when one row repeats a long string", async () => {
    const long = "가".repeat(32_000);
    const cells = Array.from(
      { length: 5000 },
      () => `<c t="inlineStr"><is><t>x</t></is></c><c t="s"><v>0</v></c>`,
    ).join("");
    const bytes = workbook([{ name: "A", rows: `<row>${cells}</row>` }], {
      "xl/sharedStrings.xml": `<sst><si><t>${long}</t></si></sst>`,
    });
    const { text = "", truncated } = await read(await find(bytes, "a.xlsx"));
    expect(truncated).toBe(true);
    const size = new TextEncoder().encode(text).length;
    expect(size).toBeLessThanOrEqual(MAX_FILE_TEXT_BYTES);
    expect(size).toBeGreaterThan(MAX_FILE_TEXT_BYTES - 3);
    expect(text).not.toContain("\uFFFD");
  });

  it("stops at a bound when it unpacks to far more than it weighs", async () => {
    const strings = `<sst>${"<si><t/></si>".repeat(6_000_000)}</sst>`;
    const bytes = workbook([{ name: "A", rows: ONE_CELL }], {
      "xl/sharedStrings.xml": strings,
    });
    expect(bytes.length).toBeLessThan(1024 * 1024);
    await expect(
      find(bytes, "a.xlsx").then((found) => read(found)),
    ).rejects.toThrow(/too large/u);
  }, 20_000);
});

describe("identify an image", () => {
  it("knows what the engine takes unchanged", () => {
    const mebibytes = (count: number) => count * 1024 * 1024;
    expect(pixelSize(png(30, 20))).toEqual({ width: 30, height: 20 });
    expect(pixelSize(jpeg(4000, 3000))).toEqual({ width: 4000, height: 3000 });
    expect(fitsUnchanged(mebibytes(4), { width: 8000, height: 5000 })).toBe(
      true,
    );
    expect(fitsUnchanged(mebibytes(4) + 1, null)).toBe(false);
    expect(fitsUnchanged(1, { width: 8001, height: 1 })).toBe(false);
    expect(fitsUnchanged(1, { width: 7000, height: 7000 })).toBe(false);
  });

  it("makes a smaller JPEG on white of one that is too large", async () => {
    const { draw, fill, context } = openPictures(10_000, 5000);
    const found = await find(png(10_000, 5000), "a.png");
    if (typeof found === "string" || found.kind !== "image") throw new Error();
    expect(found.image.image.type).toBe("image/jpeg");
    expect(found.image.url).toBe(`data:image/jpeg;base64,${btoa("jpeg")}`);
    const [, , , width = 0, height = 0] = draw.mock.calls[0] ?? [];
    expect(Number(width) * Number(height)).toBeLessThanOrEqual(4096 * 4096);
    expect(Number(width) / Number(height)).toBeCloseTo(2, 2);
    expect(context.fillStyle).toBe("white");
    expect(fill.mock.invocationCallOrder[0]).toBeLessThan(
      draw.mock.invocationCallOrder[0] ?? 0,
    );
  });

  it("converts other pictures this browser opens, whatever they are called", async () => {
    openPictures(10, 10);
    const webp = new TextEncoder().encode("RIFF\0\0\0\0WEBPVP8 \0");
    const heic = new TextEncoder().encode("\0\0\0\x18ftypheic\0\0\0\0");
    for (const bytes of [webp, heic]) {
      expect(await find(Uint8Array.from(bytes), "photo")).toMatchObject({
        kind: "image",
        image: { image: { type: "image/jpeg" } },
      });
    }
  });

  it("names a format to use for one it cannot open", async () => {
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(() => Promise.reject(new Error("no"))),
    );
    expect(await find("\0\xff", "a.heic", "image/heic")).toMatch(
      /JPEG or PNG/u,
    );
    // Without opening what would fill the memory.
    expect(await find(png(60_000, 60_000), "a.png")).toMatch(/too large/u);
    expect(createImageBitmap).toHaveBeenCalledOnce();
  });
});

describe("cutText", () => {
  it("cuts before a character that does not fit and drops NUL", () => {
    const text = `${"a".repeat(MAX_FILE_TEXT_BYTES - 2)}\0가`;
    const cut = cutText(text);
    expect(cut.truncated).toBe(true);
    expect(cut.text).toBe("a".repeat(MAX_FILE_TEXT_BYTES - 2));
    expect(cutText("a\0b")).toEqual({ text: "ab", truncated: false });
  });
});
