import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import type { DrawingRequest } from "./drawing";
import { Markdown } from "./Markdown";
import { MessageText } from "./MessageText";

/** What the worker was asked for, and whether it answers. */
let requests: DrawingRequest[] = [];
let answers = true;
const terminate = vi.fn();

/** Runs the real worker's code in the page, after the message was sent. */
class PageWorker {
  onmessage: ((event: { data: unknown }) => void) | null = null;
  terminate = terminate;

  postMessage(data: DrawingRequest) {
    requests.push(data);
    if (!answers) return;
    queueMicrotask(() => {
      const reply = vi
        .spyOn(window, "postMessage")
        .mockImplementation((drawing: unknown) => {
          this.onmessage?.({ data: drawing });
        });
      window.onmessage?.(new MessageEvent("message", { data }));
      reply.mockRestore();
    });
  }
}

const fenced = (source: string) => `\`\`\`mermaid\n${source}\n\`\`\``;

/** Lets the lazy component load and the worker answer. */
const settle = () =>
  act(async () => {
    await import("./Diagram");
    await new Promise((resolve) => {
      setTimeout(resolve);
    });
  });

const diagram = () =>
  screen.queryByRole("button", { name: /^Open .+ diagram$/u });
const copyButton = () => screen.queryByRole("button", { name: "Copy code" });

/** The SVG that shows, parsed. */
function svg(): Document {
  const src = diagram()?.querySelector("img")?.src ?? "";
  const [type, data = ""] = src.split(/,(.*)/su);
  expect(type).toBe("data:image/svg+xml");
  return new DOMParser().parseFromString(
    decodeURIComponent(data),
    "image/svg+xml",
  );
}

beforeAll(async () => {
  await import("./drawing.worker");
});

beforeEach(() => {
  requests = [];
  answers = true;
  terminate.mockClear();
  vi.stubGlobal("Worker", PageWorker);
  // Without a canvas, labels are measured with a table.
  vi.stubGlobal(
    "OffscreenCanvas",
    class {
      getContext = () => null;
    },
  );
});

describe("a mermaid block", () => {
  it("becomes its diagram, with the code one press away", async () => {
    const source = "flowchart TD\n  A[주문 접수] -->|네| B{결제}";
    const { container } = render(<Markdown text={fenced(source)} />);
    expect(container.querySelector("pre")).toHaveProperty(
      "textContent",
      source,
    );
    await settle();
    expect(diagram()).toHaveAccessibleName("Open flowchart diagram");
    expect(container.querySelector("pre")).toBeNull();
    expect(copyButton()).toBeNull();
    expect(svg().documentElement.textContent).toContain("주문 접수");

    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Show code" }));
    expect(container.querySelector("pre")).toHaveProperty(
      "textContent",
      source,
    );
    expect(copyButton()).toBeVisible();
    expect(diagram()).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show diagram" }));
    expect(diagram()).toBeVisible();
  });

  it("is drawn in a quote, a list and with a longer fence", async () => {
    render(
      <Markdown
        text={[
          '> ```mermaid\n> pie\n> "a" : 1\n> ```',
          "- ```mermaid\n  sequenceDiagram\n  A->>B: hi\n  ```",
          "~~~~ Mermaid\nstateDiagram-v2\n[*] --> a\n~~~~~",
        ].join("\n\n")}
      />,
    );
    await settle();
    expect(
      screen
        .getAllByRole("button", { name: /^Open/u })
        .map((button) => button.getAttribute("aria-label")),
    ).toEqual([
      "Open pie diagram",
      "Open sequence diagram",
      "Open state diagram",
    ]);
  });

  it("stays code until its end is there, and is drawn only once", async () => {
    const text = `${fenced("flowchart TD\n  s1 --> s2")}\n\nAnd so on.`;
    const end = text.indexOf("\n\nAnd");
    const { container, rerender } = render(
      <Markdown text={text.slice(0, end - 1)} />,
    );
    for (const length of [20, end - 1]) {
      rerender(<Markdown text={text} length={length} />);
      await settle();
      expect(container.querySelector("pre")).not.toBeNull();
      expect(requests).toEqual([]);
    }
    for (let length = end; length <= text.length; length += 1) {
      rerender(<Markdown text={text.slice(0, length)} />);
      await settle();
      expect(diagram()).not.toBeNull();
    }
    expect(requests).toHaveLength(1);
  });

  it.each([
    ["does not parse", "flowchart TD\n  A[oops", 1],
    ["is of no known kind", "hello there", 1],
    ["is too long", `flowchart TD\n${"  a --> b\n".repeat(2_100)}`, 1],
    [
      "has too many edges",
      `flowchart TD\n${Array.from({ length: 501 }, (_, i) => `a${String(i % 9)}-->b`).join("\n")}`,
      1,
    ],
    [
      "draws too large",
      `flowchart TD\n${Array.from({ length: 200 }, (_, i) => `a${String(i)}-->a${String(i + 1)}`).join("\n")}`,
      1,
    ],
    ["hides characters", "flowchart TD\n  A[pay\u202Eyap] --> B", 0],
  ])("stays code when it %s", async (_why, source, asked) => {
    const { container } = render(<Markdown text={fenced(source)} />);
    await settle();
    expect(requests).toHaveLength(asked);
    expect(container.querySelector("pre")).not.toBeNull();
    // Neither the diagram nor the button that swaps it.
    expect(screen.getAllByRole("button")).toEqual([copyButton()]);
  });

  it("stays code when drawing it takes too long, and the next is drawn", async () => {
    await import("./Diagram");
    vi.useFakeTimers();
    try {
      answers = false;
      const { container } = render(
        <Markdown
          text={`${fenced("flowchart TD\n  slow")}\n\n${fenced("flowchart TD\n  quick")}`}
        />,
      );
      await act(() => vi.advanceTimersByTimeAsync(0));
      expect(requests).toHaveLength(1);
      answers = true;
      await act(() => vi.advanceTimersByTimeAsync(10_000));
      expect(terminate).toHaveBeenCalled();
      expect(container.querySelectorAll("pre")).toHaveLength(1);
      expect(svg().documentElement.textContent).toContain("quick");
    } finally {
      vi.useRealTimers();
    }
  });

  it("holds nothing that runs, loads or leads anywhere", async () => {
    render(
      <Markdown
        text={fenced(`---
config:
  themeCSS: "*{background:url(https://evil.example/css)}"
  themeVariables:
    pie1: "url(https://evil.example/pie)"
---
%%{init: {"securityLevel":"loose","htmlLabels":true}}%%
flowchart TD
  A["<script>alert(1)</script><img src=https://evil.example/a.png onerror=alert(1)>"] --> B[ok]
  A@{img: "https://evil.example/b.png"}
  C["\`**bold** <a href='https://evil.example'>x</a>\`"] --> D[fa:fa-car car]
  click A "https://evil.example" _blank
  click B "javascript:alert(1)"
  click C call alert(1)
  style B fill:red`)}
      />,
    );
    await settle();
    const drawn = svg();
    expect(drawn.querySelector("parsererror")).toBeNull();
    expect(
      drawn.querySelector("script, a, image, foreignObject, use, iframe"),
    ).toBeNull();
    for (const element of drawn.querySelectorAll("*")) {
      for (const { name, value } of element.attributes) {
        expect(name).not.toMatch(/^on|href/iu);
        expect(value).not.toMatch(/evil|javascript|url\(/iu);
      }
    }
    expect(drawn.querySelector("style")?.textContent).not.toMatch(/evil/u);
    expect(document.querySelector("a, script")).toBeNull();
  });

  it("takes on the colors of another theme without being drawn again", async () => {
    const root = document.documentElement;
    root.style.setProperty("--background", "white");
    try {
      render(<Markdown text={fenced("flowchart TD\n  themed")} />);
      await settle();
      expect(svg().querySelector("style")?.textContent).toContain(
        "--pele-bg:white;",
      );
      root.style.setProperty("--background", "black");
      root.classList.add("dark");
      await settle();
      expect(svg().querySelector("style")?.textContent).toContain(
        "--pele-bg:black;",
      );
      expect(requests).toHaveLength(1);
    } finally {
      root.classList.remove("dark");
      root.style.removeProperty("--background");
    }
  });

  it("opens large, where a right click is not one on the message", async () => {
    const onQuickActions = vi.fn();
    render(
      <MessageText
        text={fenced("flowchart TD\n  large")}
        onQuickActions={onQuickActions}
      />,
    );
    await settle();
    const opener = screen.getByRole("button", {
      name: "Open flowchart diagram",
    });
    fireEvent.contextMenu(opener);
    expect(onQuickActions).toHaveBeenCalledOnce();

    fireEvent.click(opener);
    const dialog = screen.getByRole("dialog", { name: "Diagram" });
    fireEvent.contextMenu(dialog);
    expect(onQuickActions).toHaveBeenCalledOnce();

    fireEvent.keyDown(dialog, { key: "Escape" });
    await settle();
    expect(opener).toHaveFocus();
  });
});
