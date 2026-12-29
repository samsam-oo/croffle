/** Small PDF files for tests, made here from nothing. */

/** Bytes of "안녕하세요" and "감사합니다" in the Korean encoding of Windows. */
export const HELLO = "bec8b3e7c7cfbcbcbfe4";
export const THANKS = "b0a8bbe7c7d5b4cfb4d9";

/**
 * A Korean font as older programs name one: not embedded, and in a predefined
 * encoding only, so its characters are known from the CMap files alone.
 */
const FONT = `<< /Type /Font /Subtype /Type0 /BaseFont /HYSMyeongJo-Medium
/Encoding /KSCms-UHC-H /DescendantFonts [<< /Type /Font
/Subtype /CIDFontType0 /BaseFont /HYSMyeongJo-Medium /DW 1000
/CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 2 >>
/FontDescriptor << /Type /FontDescriptor /FontName /HYSMyeongJo-Medium
/Flags 6 /FontBBox [0 -148 1001 880] /ItalicAngle 0 /Ascent 880
/Descent -148 /CapHeight 880 /StemV 93 >> >>] >>`;

/** A lock no empty password opens. */
const LOCK = `/ID [<${"00".repeat(16)}> <${"00".repeat(16)}>]
/Encrypt << /Filter /Standard /V 1 /R 2 /P -4 /O <${"11".repeat(32)}>
/U <${"22".repeat(32)}> >>`;

/**
 * A PDF with a page for each of `pages`, which are its lines, each the hex
 * bytes of Korean text; a page without any has only a drawn box.
 */
export function pdfFile(
  pages: readonly (readonly string[])[],
  { locked = false } = {},
): Uint8Array<ArrayBuffer> {
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    `<< /Type /Pages /Count ${String(pages.length)} /Kids [${pages
      .map((_, index) => `${String(4 + 2 * index)} 0 R`)
      .join(" ")}] >>`,
    FONT,
    ...pages.flatMap((lines, index) => {
      const drawing =
        lines.length === 0
          ? "10 10 50 50 re f"
          : `BT /F1 12 Tf 20 700 Td ${lines
              .map((line) => `<${line}> Tj 0 -20 Td`)
              .join(" ")} ET`;
      return [
        `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842]
/Resources << /Font << /F1 3 0 R >> >> /Contents ${String(5 + 2 * index)} 0 R >>`,
        `<< /Length ${String(drawing.length)} >>\nstream\n${drawing}\nendstream`,
      ];
    }),
  ];
  let file = "%PDF-1.4\n";
  const offsets = objects.map((object, index) => {
    const offset = file.length;
    file += `${String(index + 1)} 0 obj\n${object}\nendobj\n`;
    return `${String(offset).padStart(10, "0")} 00000 n \n`;
  });
  const size = String(objects.length + 1);
  file += `xref\n0 ${size}\n0000000000 65535 f \n${offsets.join("")}trailer
<< /Size ${size} /Root 1 0 R ${locked ? LOCK : ""} >>
startxref\n${String(file.length)}\n%%EOF\n`;
  return Uint8Array.from(new TextEncoder().encode(file));
}
