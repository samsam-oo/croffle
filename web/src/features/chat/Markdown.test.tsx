import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Markdown } from "./Markdown";

/** One of each kind of block, as written, by name. */
const BLOCKS: readonly (readonly [string, string])[] = [
  ["paragraph", "First **para** here."],
  ["list", "- one\n- two"],
  ["code block", "```\n  indented code\n```"],
  ["table", "| a | b |\n| - | - |\n| 1 | 2 |"],
  ["closing paragraph", "Last [link](https://example.com/) and `code`."],
];
const TEXT = BLOCKS.map(([, source]) => source).join("\n\n");

describe("Markdown while revealed", () => {
  it.each<readonly [string, string]>([
    ...BLOCKS,
    ["nested list", "1. one **two**\n   - `three` four\n2. five"],
    ["quote", "> one *two*\n> three\n\nfour"],
    ["escapes", "one \\*two\\* &amp; three"],
    ["address", "write to ada@example.com today"],
    ["emoji", "one 👩‍👩‍👧 **two 👍**"],
    ["heading", "## One ~~two~~\n\n---\n\nthree"],
  ])("only ever adds to what shows of a %s", (_name, source) => {
    const text = `Before.\n\n${source}`;
    const { container, rerender } = render(<Markdown text={text} length={0} />);
    let before = "";
    for (let length = 1; length <= text.length; length += 1) {
      rerender(<Markdown text={text} length={length} />);
      const now = container.textContent;
      expect(now.startsWith(before)).toBe(true);
      before = now;
    }
    const revealed = container.innerHTML;
    rerender(<Markdown key="whole" text={text} />);
    expect(container.innerHTML).toBe(revealed);
  });

  it("shows formatted text as formatted from its first character on", () => {
    const text = "See **this part** and `that`.";
    const { container, rerender } = render(
      <Markdown text={text} length={text.indexOf("is part")} />,
    );
    expect(container.querySelector("strong")).toHaveTextContent(/^th$/u);
    expect(container).toHaveTextContent(/^See th$/u);
    rerender(<Markdown text={text} length={text.indexOf("at`")} />);
    expect(container.querySelector("code")).toHaveTextContent(/^th$/u);
  });

  it.each([
    ["a line that goes on with the paragraph after all", "one\n#tag\n#2 two"],
    ["a heading made by the line below it", "one\n\ntwo\n---\nthree"],
    ["a rule that turns into strong text", "one\n***two***\n\nthree"],
    ["a list that goes on after a blank line", "- one\n\n  two\n\n- three"],
    ["a table under a paragraph", "one\n\n| a |\n| - |\n| 1 |\n\ntwo"],
    ["a fence that is never closed", "one\n\n```\ntwo\n\n# three"],
    [
      "a definition of what came before",
      "[a] and [b]\n\ntwo\nthree\n\n[a]: http://a.b/\n\nc",
    ],
    ["indented code after a list", "- one\n\ntwo\n\n    three\n\n    four"],
  ])("grows into what it is at once with %s", (_name, text) => {
    // By characters, then again by whole blocks, as a late piece may bring.
    const whole = Array.from(text.matchAll(/\n\n|$/gu), ({ index }) => index);
    const { container, rerender } = render(<div />);
    const lengths = Array.from(text, (_, index) => index + 1).concat(whole);
    for (const [step, length] of lengths.entries()) {
      const start = text.slice(0, length);
      rerender(
        <>
          <div>
            <Markdown text={start} />
          </div>
          <div>
            <Markdown key={step} text={start} />
          </div>
        </>,
      );
      const [grown, alone] = container.children;
      expect(grown?.innerHTML).toBe(alone?.innerHTML);
    }
  });

  it("keeps revealed blocks in place while the rest comes in", () => {
    // Up to the end of "- one", then into "- two".
    const { rerender } = render(<Markdown text={TEXT} length={27} />);
    const first = screen.getByText("para").closest("p");
    expect(first).not.toBeNull();
    const list = screen.getByText("one").closest("ul");

    rerender(<Markdown text={TEXT} length={32} />);
    expect(screen.getByText("tw")).toBeInTheDocument();
    expect(screen.getByText("para").closest("p")).toBe(first);
    expect(screen.getByText("one").closest("ul")).toBe(list);

    rerender(<Markdown text={TEXT} />);
    expect(screen.getByText("para").closest("p")).toBe(first);
    expect(screen.getByText("one").closest("ul")).toBe(list);
    expect(screen.getByRole("link", { name: "link" })).toHaveAttribute(
      "href",
      "https://example.com/",
    );
  });

  it("keeps the revealed part inactive and unfinished marks as typed", () => {
    const text = "Intro.\n\n[click](javascript:alert(1)) and **more text";
    const { container } = render(
      <Markdown text={text} length={text.indexOf("ore")} />,
    );
    expect(container.querySelector("a, strong")).toBeNull();
    expect(container).toHaveTextContent(
      /^Intro\.\s*\[click\]\(javascript:alert\(1\)\) and \*\*m$/u,
    );
  });
});

describe("Markdown links", () => {
  it.each([
    ["[open](slack://channel?id=C1)", "open", "slack://channel?id=C1"],
    ["[song](spotify:track:1)", "song", "spotify:track:1"],
    ["<mailto:ada@example.com>", "mailto:ada@example.com", undefined],
    ["<vscode://file/a.ts>", "vscode://file/a.ts", undefined],
    ["[a][b]\n\n[b]: zoommtg://join?x=1", "a", "zoommtg://join?x=1"],
  ])("links %s to its app", (text, name, href = name) => {
    render(<Markdown text={text} />);
    const link = screen.getByRole("link", { name });
    expect(link).toHaveAttribute("href", href);
    expect(link).toHaveAttribute("target", "_blank");
  });

  it.each([
    "[x](JavaScript:alert)",
    "[x](file:///etc/hosts)",
    "[x](search-ms:query=a)",
    "<smb://host.example.com/share>",
    "a vector<std::string> or <xs:element>",
  ])("keeps %s as text", (text) => {
    const { container } = render(<Markdown text={text} />);
    expect(container.querySelector("a")).toBeNull();
    expect(container.textContent).toBe(text);
  });

  describe("to this app itself", () => {
    const page = `${window.location.origin}/chats/7/messages/12`;

    /** Clicks a link to `href`; whether the browser was left to follow it. */
    function click(href: string): boolean {
      render(<Markdown text={`[page](${href})`} />);
      return fireEvent.click(screen.getByRole("link", { name: "page" }));
    }

    afterEach(() => {
      vi.unstubAllGlobals();
      window.history.replaceState(null, "", "/");
    });

    it("open in the native app's only window", () => {
      vi.stubGlobal("isTauri", true);
      expect(click(page)).toBe(false);
      expect(window.location.href).toBe(page);
    });

    it.each([
      `${window.location.origin}/api/bots`,
      "https://example.com/chats/7",
    ])("leave %s to the shell", (href) => {
      vi.stubGlobal("isTauri", true);
      expect(click(href)).toBe(true);
      expect(window.location.pathname).toBe("/");
    });

    it("open a new tab in a browser", () => {
      expect(click(page)).toBe(true);
      expect(window.location.pathname).toBe("/");
    });
  });
});

describe("Markdown with a leading mention", () => {
  it.each([
    ["Markdown in the name", "@**Bo**_ hi", 0, 8, "@**Bo**_ hi"],
    ["leading white space", "\n  @Bo hi", 3, 6, "@Bo hi"],
    ["a pipe in the name over a table row", "@a|b c\n| - |", 0, 4, "@a|b c"],
  ])("shows it as written with %s", (_name, text, start, end, shown) => {
    const label = text.slice(start, end);
    const { container } = render(
      <Markdown text={text} mentions={[{ start, end, label }]} />,
    );
    const marks = container.querySelectorAll(".mention-highlight");
    expect(marks).toHaveLength(1);
    expect(marks[0]?.textContent).toBe(label);
    expect(container.querySelector("strong")).toBeNull();
    expect(container.textContent).toBe(shown);
  });

  it("keeps the rest of the message as Markdown", () => {
    const { container } = render(
      <Markdown
        text="@Bo **hi** at a@example.com"
        mentions={[{ start: 0, end: 3, label: "@Bo" }]}
      />,
    );
    expect(container.querySelector(".mention-highlight")?.textContent).toBe(
      "@Bo",
    );
    expect(container.querySelector("strong")).toHaveTextContent(/^hi$/u);
    expect(container.textContent).toBe("@Bo hi at a@example.com");
  });

  it("highlights each of several leading mentions by its label, also across lines", () => {
    const text = "@Bo @**Al**  @all\n@#12 *hi* @Bo";
    const { container } = render(
      <Markdown
        text={text}
        mentions={[
          { start: 0, end: 3, label: "@Bo" },
          { start: 4, end: 11, label: "@**Al**" },
          { start: 13, end: 17, label: "@all" },
          { start: 18, end: 22, label: "@_Cy_ (2)" },
        ]}
      />,
    );
    const marks = [...container.querySelectorAll(".mention-highlight")];
    expect(marks.map((mark) => mark.textContent)).toEqual([
      "@Bo",
      "@**Al**",
      "@all",
      "@_Cy_ (2)",
    ]);
    expect(container.querySelector("strong")).toBeNull();
    expect(container.querySelector("em")).toHaveTextContent(/^hi$/u);
    expect(container.textContent).toBe("@Bo @**Al**  @all\n@_Cy_ (2) hi @Bo");
  });

  it("shows it as written but plain in indented code", () => {
    const { container } = render(
      <Markdown
        text="    @Bo hi"
        mentions={[{ start: 4, end: 7, label: "@Bo" }]}
      />,
    );
    expect(container.querySelector(".mention-highlight")).toBeNull();
    expect(container.querySelector("code")?.textContent).toBe("@Bo hi");
  });

  it("shows it whole as soon as it starts", () => {
    const text = "@Bo*x* hi\n\nmore";
    const mentions = [{ start: 0, end: 6, label: "@Bo*x*" }];
    const { container, rerender } = render(
      <Markdown text={text} length={4} mentions={mentions} />,
    );
    expect(container.textContent).toBe("@Bo*x*");

    rerender(<Markdown text={text} length={8} mentions={mentions} />);
    expect(container.querySelector(".mention-highlight")?.textContent).toBe(
      "@Bo*x*",
    );
    expect(container.querySelector("em")).toBeNull();
    expect(container.textContent).toBe("@Bo*x* h");
  });

  it("never shows part of an ID while it is revealed", () => {
    const text = "@#12 hi\n\nmore";
    const mentions = [{ start: 0, end: 4, label: "@Bo" }];
    const { container, rerender } = render(
      <Markdown text={text} length={2} mentions={mentions} />,
    );
    expect(container.textContent).toBe("@Bo");
    rerender(<Markdown text={text} length={6} mentions={mentions} />);
    expect(container.textContent).toBe("@Bo h");
  });
});
