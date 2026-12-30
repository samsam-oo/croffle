import type {
  InlineCode,
  Link,
  LinkReference,
  PhrasingContent,
  Table,
  Text,
} from "mdast";

import type { Formatted } from "../../copyText";

/** How the message shows the parts of a table, which its copy follows. */
export interface Shown {
  /** The text of a leaf, with the mentions it holds as they show. */
  readonly text: (node: Text | InlineCode) => string;
  /** Where a link leads; null for one that shows as it was written. */
  readonly href: (node: Link | LinkReference) => string | null;
  /** What a node was written as; null where that is not known. */
  readonly source: (node: PhrasingContent) => string | null;
}

const ENTITIES: Readonly<Record<string, string>> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
};

function escaped(text: string): string {
  return text.replace(/[&<>"]/gu, (char) => ENTITIES[char] ?? char);
}

function plain(text: string): Formatted {
  return { html: escaped(text), text };
}

function within(tag: string, { html, text }: Formatted): Formatted {
  return { html: `<${tag}>${html}</${tag}>`, text };
}

function inline(nodes: readonly PhrasingContent[], shown: Shown): Formatted {
  let html = "";
  let text = "";
  for (const node of nodes) {
    const part = phrase(node, shown);
    html += part.html;
    text += part.text;
  }
  return { html, text };
}

/** One node inside a cell; what the message shows as written stays text. */
function phrase(node: PhrasingContent, shown: Shown): Formatted {
  switch (node.type) {
    case "text":
      return plain(shown.text(node));
    case "inlineCode":
      return within("code", plain(shown.text(node)));
    case "strong":
      return within("strong", inline(node.children, shown));
    case "emphasis":
      return within("em", inline(node.children, shown));
    case "delete":
      return within("del", inline(node.children, shown));
    case "break":
      return { html: "<br>", text: "\n" };
    case "link":
    case "linkReference": {
      const href = shown.href(node);
      if (href === null) {
        break;
      }
      const { html, text } = inline(node.children, shown);
      return { html: `<a href="${escaped(href)}">${html}</a>`, text };
    }
  }
  const source = shown.source(node);
  if (source !== null) {
    return plain(source);
  }
  return "children" in node ? inline(node.children, shown) : plain("");
}

/**
 * A table for the clipboard: as HTML without anything of the page's own, and
 * as lines of cells with tabs between them. Slack builds its table from the
 * latter, and only where every row has as many cells as the first one, so
 * short rows, the header too, are filled up to the longest.
 */
export function tableContent(node: Table, shown: Shown): Formatted {
  const width = Math.max(...node.children.map((row) => row.children.length));
  const rows = node.children.map((row) =>
    Array.from({ length: width }, (_, index) =>
      inline(row.children[index]?.children ?? [], shown),
    ),
  );
  const styles = Array.from({ length: width }, (_, index) => {
    const align = node.align?.[index] ?? null;
    return align === null ? "" : ` style="text-align: ${align}"`;
  });
  const line = (cells: readonly Formatted[], tag: "th" | "td") =>
    `<tr>${cells
      .map(
        ({ html }, index) => `<${tag}${styles[index] ?? ""}>${html}</${tag}>`,
      )
      .join("")}</tr>`;
  const [head = [], ...body] = rows;
  const lines = body.map((cells) => line(cells, "td")).join("");
  return {
    html: `<table><thead>${line(head, "th")}</thead>${
      lines === "" ? "" : `<tbody>${lines}</tbody>`
    }</table>`,
    text: rows
      .map((cells) =>
        cells
          // Either would start another cell or row.
          .map(({ text }) => text.replace(/[\t\n\v\f\r\u2028\u2029]+/gu, " "))
          .join("\t"),
      )
      .join("\n"),
  };
}
