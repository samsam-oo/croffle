import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, onTestFinished, vi } from "vitest";

import { ContextMenu } from "../../ui";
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

/** What shows in `element`, without the IDs that differ in each copy of it. */
function html(element: Element | undefined): string {
  return (element?.innerHTML ?? "").replace(/_r_\w+_/gu, "");
}

/** The text written in the message, without the copy button of a table. */
function written(container: Element): string {
  const copy = container.cloneNode(true);
  if (!(copy instanceof Element)) return "";
  for (const corner of copy.querySelectorAll("thead td")) corner.remove();
  return copy.textContent;
}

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
      const now = written(container);
      expect(now.startsWith(before)).toBe(true);
      before = now;
    }
    const revealed = html(container);
    rerender(<Markdown key="whole" text={text} />);
    expect(html(container)).toBe(revealed);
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
      expect(html(grown)).toBe(html(alone));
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

describe("Markdown nested too deep to show", () => {
  it.each<readonly [string, string]>([
    ["quotes", `${">".repeat(4095)}x`],
    ["lists", `${"- ".repeat(1000)}x`],
    ["emphasis", `${"*".repeat(2047)}x${"*".repeat(2047)}`],
  ])("shows %s as written", (_name, text) => {
    const { container } = render(<Markdown text={text} />);
    expect(container.textContent).toBe(text);
    expect(container.querySelector("blockquote, li, strong, em")).toBeNull();
  });

  it("still shows what is nested as deep as people write", () => {
    const { container } = render(<Markdown text={`${"> ".repeat(20)}x`} />);
    expect(container.querySelectorAll("blockquote")).toHaveLength(20);
    expect(container.textContent).toBe("x");
  });
});

describe("the copy button of a code block", () => {
  const button = () => screen.queryByRole("button", { name: "Copy code" });

  /** In a quote, with a language, a hidden character, and white space. */
  const QUOTED = "> ```ts\n>   a\u200Bb  \n>\n> c\n> ```\n\nand `inline`";
  const CODE = "  a\u200Bb  \n\nc";

  /** The browser on plain HTTP, whose older copy command answers `answer`. */
  function onPlainHttp(answer: boolean): readonly string[] {
    vi.spyOn(navigator, "clipboard", "get").mockReturnValue(
      undefined as unknown as Clipboard,
    );
    const copied: string[] = [];
    Object.defineProperty(document, "execCommand", {
      configurable: true,
      value: () => {
        const copy = Object.assign(new Event("copy", { bubbles: true }), {
          clipboardData: {
            setData: (_type: string, text: string) => copied.push(text),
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

  it("copies exactly what is in the block, and says so for a moment", async () => {
    const user = userEvent.setup();
    render(<Markdown text={QUOTED} />);
    await user.click(screen.getByRole("button", { name: "Copy code" }));
    await expect(navigator.clipboard.readText()).resolves.toBe(CODE);
    expect(screen.getByRole("status")).toHaveTextContent("Copied.");
  });

  it("copies the same from the menu of a right click on the code", async () => {
    const user = userEvent.setup();
    const { container } = render(
      <>
        <Markdown text={QUOTED} />
        <ContextMenu />
      </>,
    );
    const code = container.querySelector("pre");
    if (code === null) throw new Error("no code block");
    await user.pointer({ keys: "[MouseRight]", target: code });
    await user.click(screen.getByRole("menuitem", { name: "Copy code" }));
    await expect(navigator.clipboard.readText()).resolves.toBe(CODE);
  });

  it("goes back to a copy button after a moment", async () => {
    userEvent.setup();
    vi.useFakeTimers();
    onTestFinished(() => {
      vi.useRealTimers();
    });
    render(<Markdown text={QUOTED} />);
    fireEvent.click(screen.getByRole("button", { name: "Copy code" }));
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(screen.getByRole("status")).toHaveTextContent("Copied.");
    await act(() => vi.advanceTimersByTimeAsync(2000));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  it("copies the same on plain HTTP", async () => {
    const user = userEvent.setup();
    const copied = onPlainHttp(true);
    render(<Markdown text={QUOTED} />);
    await user.click(screen.getByRole("button", { name: "Copy code" }));
    expect(copied).toEqual([CODE]);
    expect(screen.getByRole("status")).toHaveTextContent("Copied.");
    expect(button()).toHaveFocus();
  });

  it.each([
    [
      "the clipboard",
      () => {
        vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(
          new DOMException("Write permission denied.", "NotAllowedError"),
        );
      },
    ],
    [
      "the copy command",
      () => {
        onPlainHttp(false);
      },
    ],
  ])(
    "says that it failed when the browser refuses %s",
    async (_what, refuse) => {
      const user = userEvent.setup();
      refuse();
      render(<Markdown text={QUOTED} />);
      await user.click(screen.getByRole("button", { name: "Copy code" }));
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Copy failed.",
      );
      expect(screen.queryByText("Copied.")).toBeNull();
    },
  );

  it("copies a leading mention by the name that shows", async () => {
    const user = userEvent.setup();
    render(
      <Markdown
        text="    @#12 hi"
        mentions={[{ start: 4, end: 8, label: "@Bo" }]}
      />,
    );
    await user.click(screen.getByRole("button", { name: "Copy code" }));
    await expect(navigator.clipboard.readText()).resolves.toBe("@Bo hi");
  });

  it("waits for the closing fence while the text is written", () => {
    const text = "```\none\ntwo\n```";
    const { rerender } = render(<Markdown text="" writing />);
    for (let length = 1; length < text.length; length += 1) {
      rerender(<Markdown text={text.slice(0, length)} writing />);
      expect(button()).toBeNull();
      // Nor while the rest is at hand but does not show yet.
      rerender(<Markdown text={text} length={length} />);
      expect(button()).toBeNull();
    }
    rerender(<Markdown text={text} writing />);
    expect(button()).toBeInTheDocument();
  });

  it.each([
    ["indented code", "    one"],
    ["a fence that is never closed", "```\none"],
    ["one in a quote", "> ```\n> one\n>"],
  ])("shows with %s once nothing more can be in it", (_name, text) => {
    const { rerender } = render(<Markdown text={text} writing />);
    expect(button()).toBeNull();
    rerender(<Markdown text={text} />);
    expect(button()).toBeInTheDocument();
  });

  it.each([
    ["indented code", "    one\n\nNext"],
    ["a fence in a list", "- ```\n  one\n- two"],
  ])("shows with %s that something follows", (_name, text) => {
    render(<Markdown text={text} writing />);
    expect(button()).toBeInTheDocument();
  });

  it.each([
    ["inline code", "Run `ls` now."],
    ["an empty block", "```\n```"],
  ])("is not there for %s", (_name, text) => {
    render(<Markdown text={text} />);
    expect(button()).toBeNull();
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
    expect(written(container)).toBe(shown);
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

  it("shows it before an address after an open bracket", () => {
    const { container } = render(
      <Markdown
        text="@#12 [see www.example.com"
        mentions={[{ start: 0, end: 4, label: "@Bo" }]}
      />,
    );
    expect(container.querySelector(".mention-highlight")?.textContent).toBe(
      "@Bo",
    );
    expect(container.textContent).toBe("@Bo [see www.example.com");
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

  it("highlights inline references after Korean and across formatted text, never showing ID placeholders", () => {
    const text = "앞@#12! **middle** 뒤@Bo.";
    const { container } = render(
      <Markdown
        text={text}
        mentions={[
          { start: 1, end: 5, label: "@_Cy_ (2)" },
          { start: 19, end: 22, label: "@Bo" },
        ]}
      />,
    );
    expect(
      Array.from(
        container.querySelectorAll(".mention-highlight"),
        (mark) => mark.textContent,
      ),
    ).toEqual(["@_Cy_ (2)", "@Bo"]);
    expect(container.querySelector("strong")).toHaveTextContent("middle");
    expect(container.textContent).toBe("앞@_Cy_ (2)! middle 뒤@Bo.");
  });

  it("keeps inline code readable and link destinations unchanged around inline mentions", () => {
    const code = "before `@#12` after";
    const href = "https://example.com/@#12!";
    const text = `[go](${href})`;
    const at = text.indexOf("@");
    const { container } = render(
      <>
        <Markdown
          text={code}
          mentions={[{ start: 8, end: 12, label: "@Bo" }]}
        />
        <Markdown
          text={text}
          mentions={[{ start: at, end: at + 4, label: "@Bo" }]}
        />
      </>,
    );
    expect(container.querySelector("code")).toHaveTextContent("@Bo");
    expect(container.querySelector("a")).toHaveAttribute("href", href);
    expect(container.textContent).toBe("before @Bo aftergo");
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
