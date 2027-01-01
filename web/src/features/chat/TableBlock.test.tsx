import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { setLocale } from "../../i18n";
import { Markdown } from "./Markdown";

const TABLE = "| a | b |\n| - | - |\n| 1 | 2 |";
const HTML =
  "<table><thead><tr><th>a</th><th>b</th></tr></thead>" +
  "<tbody><tr><td>1</td><td>2</td></tr></tbody></table>";
const TEXT = "a\tb\n1\t2";

const button = () => screen.queryByRole("button", { name: "Copy table" });

/** What a press copied, by type. */
type Copied = Record<string, string>;

/** A browser with the whole Clipboard API, whose writes `answer` settles. */
function withClipboard(answer: () => Promise<void> = () => Promise.resolve()) {
  vi.stubGlobal(
    "ClipboardItem",
    class {
      readonly data: Readonly<Record<string, Blob>>;
      constructor(data: Readonly<Record<string, Blob>>) {
        this.data = data;
      }
    },
  );
  const copied: Copied = {};
  const write = vi.fn(
    async ([item]: readonly { readonly data: Record<string, Blob> }[]) => {
      await answer();
      for (const [type, blob] of Object.entries(item?.data ?? {})) {
        expect(blob.type).toBe(type);
        copied[type] = await blob.text();
      }
    },
  );
  vi.spyOn(navigator, "clipboard", "get").mockReturnValue({
    write,
  } as unknown as Clipboard);
  return { copied, write };
}

/** The older copy command, which answers `answer`. */
function withCommand(answer: boolean): Copied {
  const copied: Copied = {};
  Object.defineProperty(document, "execCommand", {
    configurable: true,
    value: () => {
      const copy = Object.assign(new Event("copy", { bubbles: true }), {
        clipboardData: {
          setData: (type: string, text: string) => {
            copied[type] = text;
          },
        },
      });
      document.getSelection()?.anchorNode?.dispatchEvent(copy);
      return answer;
    },
  });
  onTestFinished(() => {
    Reflect.deleteProperty(document, "execCommand");
  });
  return copied;
}

/** Copies the table in `text` and returns the rows of each format. */
async function copy(
  text: string,
  mentions?: Parameters<typeof Markdown>[0]["mentions"],
) {
  const user = userEvent.setup();
  const { copied } = withClipboard();
  render(<Markdown text={text} mentions={mentions} />);
  await user.click(screen.getByRole("button", { name: "Copy table" }));
  await screen.findByText("Copied.");
  const html = copied["text/html"] ?? "";
  return {
    html,
    cells: Array.from(html.matchAll(/<t[hd]\b[^>]*>(.*?)<\/t[hd]>/gu), (cell) =>
      String(cell[1]),
    ),
    rows: (copied["text/plain"] ?? "")
      .split("\n")
      .map((row) => row.split("\t")),
  };
}

describe("the copy button of a table", () => {
  it("copies the table with its alignment, and says so", async () => {
    const { html, rows } = await copy(
      "| a | b | c | d |\n| - | :- | :-: | -: |\n| 1 | 2 | 3 | 4 |",
    );
    expect(html).toBe(
      '<table><thead><tr><th>a</th><th style="text-align: left">b</th>' +
        '<th style="text-align: center">c</th>' +
        '<th style="text-align: right">d</th></tr></thead>' +
        '<tbody><tr><td>1</td><td style="text-align: left">2</td>' +
        '<td style="text-align: center">3</td>' +
        '<td style="text-align: right">4</td></tr></tbody></table>',
    );
    expect(rows).toEqual([
      ["a", "b", "c", "d"],
      ["1", "2", "3", "4"],
    ]);
    expect(screen.getByRole("status")).toHaveTextContent("Copied.");
  });

  it.each([
    ["**b** *i* ~~s~~", "<strong>b</strong> <em>i</em> <del>s</del>", "b i s"],
    ["`x\\|<y>`", "<code>x|&lt;y&gt;</code>", "x|<y>"],
    [
      '[**a** "b"](https://example.com/?a=1&b=2)',
      '<a href="https://example.com/?a=1&amp;b=2"><strong>a</strong> &quot;b&quot;</a>',
      'a "b"',
    ],
    ["[a][ref]", '<a href="https://example.com/ref">a</a>', "a"],
    // What the message shows as written is copied as written.
    [
      "<script>x</script>",
      "&lt;script&gt;x&lt;/script&gt;",
      "<script>x</script>",
    ],
    ["1<br>2", "1&lt;br&gt;2", "1<br>2"],
    ["[a](javascript:b)", "[a](javascript:b)", "[a](javascript:b)"],
    ["[a](/b)", "[a](/b)", "[a](/b)"],
    ["![a](https://b.c/d)", "![a](https://b.c/d)", "![a](https://b.c/d)"],
    ["<std::string>", "&lt;std::string&gt;", "<std::string>"],
    // Hidden characters stay what they are; a tab would start another cell.
    ["a\u200Bb", "a\u200Bb", "a\u200Bb"],
    ["a\tb&#10;c", "a\tb\nc", "a b c"],
  ])("copies %j as the message shows it", async (cell, html, text) => {
    const { html: whole, rows } = await copy(
      `| h | i |\n| - | - |\n| ${cell} | 2 |\n\n[ref]: https://example.com/ref`,
    );
    expect(whole).toContain(`<tbody><tr><td>${html}</td><td>2</td></tr>`);
    expect(rows).toEqual([
      ["h", "i"],
      [text, "2"],
    ]);
  });

  it("fills up rows that are short, the header too", async () => {
    const { cells, rows } = await copy(
      "| a | b |\n| - | - |\n| 1 |\n| 1 | 2 | 3 |",
    );
    expect(rows).toEqual([
      ["a", "b", ""],
      ["1", "", ""],
      ["1", "2", "3"],
    ]);
    expect(cells).toEqual(rows.flat());
  });

  it("keeps the reader's place as a table grows and copies every row", async () => {
    const user = userEvent.setup();
    const { copied } = withClipboard();
    const { rerender } = render(<Markdown text={TABLE} writing />);
    const table = screen.getByRole("table");
    const viewport = table.parentElement;
    if (viewport === null) {
      throw new Error("The table has no scroll viewport");
    }
    viewport.scrollLeft = 160;
    viewport.scrollTop = 240;
    const text = `${TABLE}\n| last | row |\n\n`;
    rerender(<Markdown text={text} writing />);
    expect(screen.getByRole("table")).toBe(table);
    expect(table.parentElement).toBe(viewport);
    expect(viewport.scrollLeft).toBe(160);
    expect(viewport.scrollTop).toBe(240);
    viewport.focus();
    expect(viewport).toHaveFocus();
    const copy = screen.getByRole("button", { name: "Copy table" });
    // In the corner over the numbers, which stay as the table scrolls.
    expect(copy.closest("td")).toBe(table.querySelector("tr > :first-child"));
    await user.click(copy);
    await screen.findByText("Copied.");
    expect(copied["text/plain"]).toBe(`${TEXT}\nlast\trow`);
    expect(copied["text/html"]).toContain("<tr><td>last</td><td>row</td></tr>");
  });

  it("numbers the rows without writing the numbers into the table", () => {
    render(<Markdown text={TABLE} />);
    const [head, ...rows] = screen.getAllByRole("row");
    expect(head?.firstElementChild).toContainElement(
      screen.getByRole("button", { name: "Copy table" }),
    );
    // Drawn by the style sheet, so selecting the table by hand leaves them out.
    expect(rows.map((row) => row.firstElementChild?.textContent)).toEqual(
      rows.map(() => ""),
    );
  });

  it("copies a table of only a header", async () => {
    const { html, rows } = await copy("| a | b |\n| - | - |");
    expect(html).toBe(
      "<table><thead><tr><th>a</th><th>b</th></tr></thead></table>",
    );
    expect(rows).toEqual([["a", "b"]]);
  });

  it.each([
    ["@#12 hi", "@B|o hi"],
    ["@#12 [see x@example.com", "@B|o [see x@example.com"],
  ])("copies the leading mention in %j by its name", async (cell, text) => {
    const { html, rows } = await copy(`${cell} | b\n--- | ---\n1 | 2`, [
      { start: 0, end: 4, label: "@B|o" },
    ]);
    expect(rows[0]).toEqual([text, "b"]);
    expect(html).toContain("<th>@B|o ");
  });

  it("waits for the line below the table while the text is written", () => {
    const text = `${TABLE}\n\n`;
    const { rerender } = render(<Markdown text="" writing />);
    for (let length = 1; length < text.length; length += 1) {
      rerender(<Markdown text={text.slice(0, length)} writing />);
      expect(button()).toBeNull();
    }
    rerender(<Markdown text={text} writing />);
    expect(button()).toBeInTheDocument();
  });

  it("is not there while the rest of the table is still to show", () => {
    const text = `> ${TABLE.replaceAll("\n", "\n> ")}\n>\n> c`;
    const end = text.indexOf("\n>\n") + 3;
    const { rerender } = render(<Markdown text={text} length={0} />);
    for (let length = 1; length < end; length += 1) {
      rerender(<Markdown text={text} length={length} />);
      expect(button()).toBeNull();
    }
    rerender(<Markdown text={text} length={end} />);
    expect(button()).toBeInTheDocument();
  });

  it("shows once the message is done", () => {
    const { rerender } = render(<Markdown text={TABLE} writing />);
    expect(button()).toBeNull();
    rerender(<Markdown text={TABLE} />);
    expect(button()).toBeInTheDocument();
  });

  it.each([
    ["is missing", undefined],
    [
      "refuses",
      () => Promise.reject(new DOMException("Denied.", "NotAllowedError")),
    ],
  ])(
    "copies both formats by the older command where the Clipboard API %s",
    async (_what, answer) => {
      const user = userEvent.setup();
      if (answer === undefined) {
        // The clipboard itself is there, as in some apps' web views.
        expect(typeof ClipboardItem).toBe("undefined");
      } else {
        withClipboard(answer);
      }
      const copied = withCommand(true);
      render(<Markdown text={TABLE} />);
      await user.click(screen.getByRole("button", { name: "Copy table" }));
      await screen.findByText("Copied.");
      expect(copied).toEqual({ "text/html": HTML, "text/plain": TEXT });
      expect(button()).toHaveFocus();
    },
  );

  it("says that it failed when the browser refuses both", async () => {
    const user = userEvent.setup();
    withClipboard(() => Promise.reject(new Error("Denied.")));
    withCommand(false);
    render(<Markdown text={TABLE} />);
    await user.click(screen.getByRole("button", { name: "Copy table" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Copy failed.");
    expect(screen.queryByText("Copied.")).toBeNull();
  });

  it("follows the language of the app", async () => {
    onTestFinished(() => setLocale("en"));
    render(<Markdown text={TABLE} />);
    await setLocale("ko");
    expect(
      await screen.findByRole("button", { name: "표 복사" }),
    ).toBeInTheDocument();
  });
});
