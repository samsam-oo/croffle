import { isTauri } from "@tauri-apps/api/core";
import { Square, SquareCheck } from "lucide-react";
import type {
  Code,
  Definition,
  Link,
  LinkReference,
  Nodes,
  Parents,
  RootContent,
  Table,
} from "mdast";
import { fromMarkdown } from "mdast-util-from-markdown";
import { gfmFromMarkdown } from "mdast-util-gfm";
import { cjkFriendlyExtension } from "micromark-extension-cjk-friendly";
import { gfmStrikethroughCjkFriendly } from "micromark-extension-cjk-friendly-gfm-strikethrough";
import { gfm } from "micromark-extension-gfm";
import {
  Fragment,
  lazy,
  memo,
  Suspense,
  useMemo,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";

import { useLocale } from "../../i18n";
import { cn } from "../../ui";
import { followOwn } from "../shell/navigation";
import { CodeBlock, Writing } from "./CodeBlock";
import { copyFormatted } from "./copyText";
import { sameElements } from "./kept";
import { PlainText } from "./PlainText";
import { safeHref } from "./safeHref";
import { TableBlock } from "./TableBlock";
import { tableContent } from "./tableContent";
import { reveal } from "./text";

/**
 * A mention in a message, as UTF-16 offsets from its start, end exclusive,
 * and what shows there: who it names, not the ID it may be written with.
 */
interface Mention {
  readonly start: number;
  readonly end: number;
  readonly label: string;
}

/** What rendering one message needs besides the tree. */
interface Context {
  /** The message as written, for nodes that are shown as their source. */
  readonly source: string;
  /** Link definitions by their normalized label. */
  readonly definitions: ReadonlyMap<string, Definition>;
  /** The leading mentions, in order, each parsed as `PLACEHOLDER`s. */
  readonly mentions: readonly Mention[];
  /** Up to where `source` shows; past its end when all of it does. */
  readonly cut: number;
}

/**
 * What a mention is parsed as, one per UTF-16 code unit: a letter, so no
 * character of a name, `*`, `_`, `|`, or `<` among them, reads as Markdown,
 * and the mention stays one run of text that marks around it cannot enter.
 */
const PLACEHOLDER = "a";

const NO_MENTIONS: readonly Mention[] = [];

/**
 * What draws a diagram, loaded with the first one. Where that fails, as
 * without a connection, its block stays code.
 */
const Diagram = lazy(() =>
  import("./Diagram").catch(() => ({
    default: ({ code }: { readonly code: ReactNode }) => <>{code}</>,
  })),
);

/** Whether `node` starts where nothing of the message shows yet. */
function unseen(node: Nodes, { cut }: Context): boolean {
  return (node.position?.start.offset ?? 0) >= cut;
}

/** The part of `value`, the text of `node`, that shows. */
function seen(value: string, node: Nodes, { source, cut }: Context): string {
  let start = node.position?.start.offset ?? 0;
  const end = node.position?.end.offset ?? 0;
  if (end <= cut) {
    return value;
  }
  if (node.type === "code" && /^ *(?:```|~~~)/u.test(source.slice(start))) {
    // Below the line of the opening fence.
    const line = source.indexOf("\n", start) + 1;
    return line === 0 ? "" : value.slice(0, Math.max(0, cut - line));
  }
  if (node.type === "inlineCode") {
    start += Math.floor((end - start - value.length) / 2);
    return value.slice(0, Math.max(0, cut - start));
  }
  // Escapes and the marks of a quote's or a list's lines are not in it.
  const length =
    value.length === end - start
      ? cut - start
      : Math.floor((value.length * (cut - start)) / (end - start));
  // Never half a character of two code units.
  return value.slice(
    0,
    /[\uDC00-\uDFFF]/.test(value.charAt(length)) ? length - 1 : length,
  );
}

/**
 * `value`, the text of `node` or its start, as the text around the leading
 * mentions it holds, and these. Only white space precedes and separates the
 * mentions in the message, so each one's placeholders are the next run of
 * them in the value.
 */
function pieces(
  value: string,
  node: Nodes,
  context: Context,
): readonly (string | Mention)[] {
  const start = node.position?.start.offset;
  const end = node.position?.end.offset;
  const held =
    start === undefined || end === undefined
      ? []
      : context.mentions.filter(
          (mention) => mention.start >= start && mention.end <= end,
        );
  const parts: (string | Mention)[] = [];
  let from = 0;
  for (const mention of held) {
    const length = mention.end - mention.start;
    const at = value.indexOf(PLACEHOLDER.repeat(length), from);
    if (at === -1) {
      break;
    }
    parts.push(value.slice(from, at), mention);
    from = at + length;
  }
  parts.push(value.slice(from));
  return parts;
}

/** `pieces` as one text, each mention by its label. */
function labeled(value: string, node: Nodes, context: Context): string {
  return pieces(value, node, context)
    .map((piece) => (typeof piece === "string" ? piece : piece.label))
    .join("");
}

/** A leaf's text as far as it shows, its leading mentions highlighted. */
function leaf(value: string, node: Nodes, context: Context): ReactNode {
  return pieces(seen(value, node, context), node, context).map((piece, index) =>
    // Pieces never move; the position is their identity.
    typeof piece === "string" ? (
      <PlainText key={index} text={piece} />
    ) : (
      <span key={index} className="mention-highlight">
        <PlainText text={piece.label} />
      </span>
    ),
  );
}

/** The text `node` was parsed from, exactly as written, as far as it shows. */
function sourceOf(node: Nodes, context: Context): string | null {
  const start = node.position?.start.offset;
  const end = node.position?.end.offset;
  return start === undefined || end === undefined
    ? null
    : context.source.slice(start, Math.min(end, context.cut));
}

/** Whether `node`, all of which shows, ends with its closing fence. */
function fenced(node: Code, context: Context): boolean {
  const written = sourceOf(node, context) ?? "";
  const last = written.lastIndexOf("\n");
  const opening = /^(?:`{3,}|~{3,})/u.exec(written)?.[0];
  if (last === -1 || opening === undefined) {
    return false;
  }
  // In a quote, its mark comes before the fence.
  const closing = /^[\s>]*(`{3,}|~{3,})\s*$/u.exec(written.slice(last + 1));
  return closing?.[1]?.startsWith(opening) === true;
}

/** `node` shown as the Markdown it was written as, as plain text. */
function literal(node: Nodes, context: Context): ReactNode {
  const source = sourceOf(node, context);
  if (source !== null) {
    return <PlainText text={source} />;
  }
  return "children" in node ? children(node, context, true) : null;
}

/**
 * Whether `node` is in angle brackets as code often is outside of code, such
 * as `<std::string>` or `<xs:element>`, which reads as an address too.
 */
function looksLikeCode(node: Link, { source }: Context): boolean {
  const start = node.position?.start.offset;
  return (
    start !== undefined &&
    source[start] === "<" &&
    !/^(?:mailto|tel):|:\/\//iu.test(node.url)
  );
}

/** Where `node` leads; null for a link that stays text. */
function hrefOf(node: Link | LinkReference, context: Context): string | null {
  if (node.type === "link") {
    return looksLikeCode(node, context) ? null : safeHref(node.url);
  }
  const definition = context.definitions.get(node.identifier);
  return definition === undefined ? null : safeHref(definition.url);
}

function link(href: string, content: ReactNode): ReactNode {
  return (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      onClick={(event) => {
        // The app has no other window for a page of its own, and the system's
        // browser may not be paired.
        if (isTauri() && followOwn(href)) {
          event.preventDefault();
        }
      }}
      className="underline underline-offset-2"
    >
      {content}
    </a>
  );
}

/**
 * Whether nothing that follows can add to the table `node`: the line below it
 * shows whole and is not one of its rows. Until then even a `#` there may
 * become one, as `#tag`.
 */
function ended(node: Table, { source, cut }: Context): boolean {
  const line = source.indexOf("\n", node.position?.end.offset ?? Infinity);
  const next = line === -1 ? -1 : source.indexOf("\n", line + 1);
  return next !== -1 && next < cut;
}

function table(node: Table, context: Context): ReactNode {
  const [head, ...body] = node.children;
  const cells = (row: Table["children"][number], header: boolean) =>
    row.children.map((cell, index) => {
      const align = node.align?.[index];
      const content = children(cell, context, true);
      return header ? (
        // Cells never move; the position is their identity.
        <th
          key={index}
          scope="col"
          className={cn(
            "bg-current/10 px-2 py-1 align-top markdown-strong",
            align === "center" && "text-center",
            align === "right" && "text-right",
            align !== "center" && align !== "right" && "text-left",
          )}
        >
          {content}
        </th>
      ) : (
        <td
          key={index}
          className={cn(
            "px-2 py-1 align-top",
            align === "center" && "text-center",
            align === "right" && "text-right",
          )}
        >
          {content}
        </td>
      );
    });
  return (
    <TableBlock
      closed={ended(node, context)}
      copy={() =>
        copyFormatted(
          tableContent(node, {
            text: (part) => labeled(part.value, part, context),
            href: (part) => hrefOf(part, context),
            source: (part) => sourceOf(part, context),
          }),
        )
      }
    >
      <table className="border-collapse">
        {head === undefined ? null : (
          <thead>
            <tr>{cells(head, true)}</tr>
          </thead>
        )}
        {body.length === 0 ? null : (
          <tbody>
            {body.map((row, index) =>
              unseen(row, context) ? null : (
                // Alternate rows take a tint instead of rules between them.
                <tr key={index} className="even:bg-current/5">
                  {cells(row, false)}
                </tr>
              ),
            )}
          </tbody>
        )}
      </table>
    </TableBlock>
  );
}

/**
 * One node as React. Raw HTML, images, unsafe or relative links, footnotes,
 * and definitions are shown as the text they were written as, so nothing
 * loads, runs, or disappears; every text reveals its hidden characters.
 * `inline` is whether the node sits inside a paragraph-like parent.
 */
function render(
  node: RootContent,
  context: Context,
  inline: boolean,
): ReactNode {
  switch (node.type) {
    case "text":
      return leaf(node.value, node, context);
    case "paragraph":
      return <p>{children(node, context, true)}</p>;
    case "heading":
      // Styled only: a message never adds headings to the page's outline.
      return (
        <p
          className={cn(
            "markdown-strong",
            node.depth === 1 && "text-xl",
            node.depth === 2 && "text-lg",
          )}
        >
          {children(node, context, true)}
        </p>
      );
    case "emphasis":
      return (
        <em className="markdown-emphasis">{children(node, context, true)}</em>
      );
    case "strong":
      return (
        <strong className="markdown-strong">
          {children(node, context, true)}
        </strong>
      );
    case "delete":
      return <del>{children(node, context, true)}</del>;
    case "inlineCode":
      return (
        <code
          className="
            rounded-sm bg-current/10 px-1 font-mono
            lg:text-xs
          "
        >
          <PlainText text={seen(node.value, node, context)} />
        </code>
      );
    case "break":
      return <br />;
    case "link":
    case "linkReference": {
      const href = hrefOf(node, context);
      return href === null
        ? literal(node, context)
        : link(href, children(node, context, true));
    }
    case "html":
    case "image":
    case "imageReference":
    case "footnoteReference":
    case "definition":
    case "footnoteDefinition":
    case "yaml":
      return inline ? literal(node, context) : <p>{literal(node, context)}</p>;
    case "code": {
      const end = node.position?.end.offset ?? Infinity;
      const whole = end <= context.cut;
      const closed = whole && fenced(node, context);
      // An indented first line makes even mentions code.
      const text = labeled(seen(node.value, node, context), node, context);
      const code = (
        <CodeBlock
          text={whole ? text : null}
          // Without a fence it ends where anything else than a quote's marks
          // comes after it.
          closed={closed || /[^\s>]/u.test(context.source.slice(end))}
        >
          <PlainText text={text} />
        </CodeBlock>
      );
      // Hidden characters are spelled out only by the code.
      return closed &&
        node.lang?.toLowerCase() === "mermaid" &&
        !reveal(node.value).some((segment) => segment.hidden) ? (
        <Suspense fallback={code}>
          <Diagram key={node.value} source={node.value} code={code} />
        </Suspense>
      ) : (
        code
      );
    }
    case "blockquote":
      return (
        <blockquote className="space-y-2 rounded-lg bg-current/5 px-3 py-1">
          {children(node, context, false)}
        </blockquote>
      );
    case "thematicBreak":
      return <hr className="border-current/20" />;
    case "list":
      return node.ordered === true ? (
        <ol
          start={node.start ?? undefined}
          className="
            list-decimal space-y-1 pl-6
            lg:pl-5
          "
        >
          {children(node, context, false)}
        </ol>
      ) : (
        <ul
          className="
            list-disc space-y-1 pl-6
            marker:text-muted-foreground
            lg:pl-5
          "
        >
          {children(node, context, false)}
        </ul>
      );
    case "listItem":
      if (node.checked === null || node.checked === undefined) {
        return <li className="space-y-1">{children(node, context, false)}</li>;
      }
      return (
        <li className="flex list-none gap-2">
          {node.checked ? (
            <SquareCheck aria-hidden="true" className="mt-1 size-4 shrink-0" />
          ) : (
            <Square aria-hidden="true" className="mt-1 size-4 shrink-0" />
          )}
          <span className="sr-only">{node.checked ? "Done: " : "To do: "}</span>
          <div className="min-w-0 space-y-1">
            {children(node, context, false)}
          </div>
        </li>
      );
    case "table":
      return table(node, context);
    case "tableRow":
    case "tableCell":
      // Only reached through `table`.
      return literal(node, context);
  }
}

function children(
  parent: Parents,
  context: Context,
  inline: boolean,
): ReactNode {
  return parent.children.map((child, index) =>
    unseen(child, context) ? null : (
      // Parsed once per text; a node's position is its identity.
      <Fragment key={index}>{render(child, context, inline)}</Fragment>
    ),
  );
}

/**
 * CommonMark with GFM, strikethrough only as `~~`, and `*` and `_` emphasis
 * and `~~` strikethrough that also open and close between punctuation and
 * adjacent Korean, Japanese, or Chinese text, as in `**Codex(코덱스)**야` and
 * `~~취소(cancel)~~했다`, which plain CommonMark and GFM leave as literal
 * marks. A later extension's constructs are tried first, so the CJK-friendly
 * strikethrough takes every `~~` before the one in `gfm`, and both refuse a
 * single `~`. The extensions hold no state of their own, so every message
 * shares them.
 */
const OPTIONS = {
  extensions: [
    gfm({ singleTilde: false }),
    cjkFriendlyExtension(),
    gfmStrikethroughCjkFriendly({ singleTilde: false }),
  ],
  mdastExtensions: [gfmFromMarkdown()],
};

/** A top-level block as React, and where it stands in the message. */
interface Block {
  readonly start: number;
  readonly end: number;
  readonly element: ReactElement;
  /** The start of it, up to where `cut` is in the message. */
  readonly upTo: (cut: number) => ReactElement;
}

/** Whether it is known where in the message all of `node` was written. */
function placed(node: Nodes): boolean {
  return (
    node.position !== undefined &&
    (!("children" in node) || node.children.every(placed))
  );
}

/**
 * The top-level blocks of `source` from offset `from` on, keyed from `first`
 * by their position. The leading `mentions` read as plain text: the engine
 * reads each as a name, whatever Markdown its characters spell. `defines`
 * tells whether a definition is among them, which any other block may use.
 */
function parse(
  source: string,
  mentions: readonly Mention[],
  from = 0,
  first = 0,
): { readonly blocks: readonly Block[]; readonly defines: boolean } {
  const text = source.slice(from);
  const own = mentions
    .filter((mention) => mention.start >= from)
    .map(({ start, end, label }) => ({
      start: start - from,
      end: end - from,
      label,
    }));
  let masked = "";
  let at = 0;
  for (const mention of own) {
    masked +=
      text.slice(at, mention.start) +
      PLACEHOLDER.repeat(mention.end - mention.start);
    at = mention.end;
  }
  const tree = fromMarkdown(masked + text.slice(at), OPTIONS);
  const definitions = new Map<string, Definition>();
  let defines = false;
  const collect = (node: Nodes) => {
    defines ||=
      node.type === "definition" || node.type === "footnoteDefinition";
    if (node.type === "definition" && !definitions.has(node.identifier)) {
      definitions.set(node.identifier, node);
    }
    if ("children" in node) {
      let before = node.position?.start;
      for (const child of node.children) {
        if (
          child.type === "text" &&
          child.position === undefined &&
          node.position !== undefined &&
          before !== undefined
        ) {
          // A text split at an address in it lost its place, without which
          // `pieces` would not find the mentions in its first part.
          child.position = { start: before, end: node.position.end };
        }
        before = child.position?.end;
        collect(child);
      }
    }
  };
  collect(tree);
  const context = { source: text, definitions, mentions: own, cut: Infinity };
  const blocks = tree.children.map((node, index): Block => {
    const start = from + (node.position?.start.offset ?? 0);
    const whole = (
      <Fragment key={first + index}>{render(node, context, false)}</Fragment>
    );
    return {
      start,
      end: from + (node.position?.end.offset ?? text.length),
      element: whole,
      upTo: (cut) => (
        <Fragment key={first + index}>
          {placed(node)
            ? render(node, { ...context, cut: cut - from }, false)
            : // An address found in the text, which lost its place: it reads
              // as if the message ended there.
              parse(source.slice(0, cut), mentions, start).blocks.map(
                ({ element }) => element,
              )}
        </Fragment>
      ),
    };
  });
  return { blocks, defines };
}

/**
 * A message as it is written. Text that only grew is parsed from its last
 * blocks on, so another piece of a long reply costs no more than of a short
 * one, and always reads as the whole text parsed at once.
 */
class Reading {
  #source = "";
  #mentions: readonly Mention[] = NO_MENTIONS;
  #blocks: readonly Block[] = [];
  #defines = false;

  of(source: string, mentions: readonly Mention[]): readonly Block[] {
    const grew =
      !this.#defines &&
      sameElements(this.#mentions, mentions) &&
      source.startsWith(this.#source);
    if (grew && source.length === this.#source.length) {
      return this.#blocks;
    }
    const done = grew ? this.#blocks.slice(0, this.#closed()) : [];
    let next = parse(source, mentions, done.at(-1)?.end ?? 0, done.length);
    if (next.defines && done.length > 0) {
      // Earlier text may refer to what is defined only now.
      done.length = 0;
      next = parse(source, mentions);
    }
    this.#source = source;
    this.#mentions = mentions;
    this.#blocks = [...done, ...next.blocks];
    this.#defines = next.defines;
    return this.#blocks;
  }

  /**
   * How many of the blocks no further text can change: those followed by a
   * block whose first line is complete. More characters on that line could
   * still make it go on with the block before, as `#` does once it is `#tag`.
   */
  #closed(): number {
    const line = this.#source.lastIndexOf("\n");
    const open = this.#blocks.findLastIndex(({ start }) => start <= line);
    return Math.max(0, open);
  }
}

/**
 * Untrusted chat text rendered as Markdown: CommonMark with GFM tables,
 * task lists, `~~strikethrough~~`, and autolinks. Only absolute http(s) links
 * become links, opening in a new tab without referrer; raw HTML, images, and
 * other links stay visible as the text that was written. A complete
 * ```mermaid block shows as its diagram (Diagram.tsx). Hidden characters
 * show as code points. Line breaks inside a paragraph stay visible where the
 * container keeps white space (`whitespace-pre-wrap`). Memoized on the text,
 * so a message is parsed again only when its text changes, and then only from
 * the block that grows (see `Reading`).
 *
 * `length` shows only the start of the text, as far as a reply has been
 * revealed, as it reads in all of the text: a mark whose end is known by then
 * never shows, so revealing more only adds to what shows. The text is parsed
 * once, not for each step.
 *
 * `mentions`, a group message's leading mentions in order, each show their
 * label, never as Markdown, on a highlight; inside code they show it without
 * one. Each shows whole as soon as it starts, so its source never does.
 *
 * `writing` tells that more text may still come. A code block or a table has
 * its copy button once it is complete: closed, or at the end of a text that is.
 */
export const Markdown = memo(function Markdown({
  text,
  length: revealed = text.length,
  writing = false,
  mentions = NO_MENTIONS,
}: {
  readonly text: string;
  /** How much of the text to show, in UTF-16 code units; all when left out. */
  readonly length?: number | undefined;
  /** Whether more text may still come; not when left out. */
  readonly writing?: boolean | undefined;
  /** The text's leading mentions, in order; none when left out. */
  readonly mentions?: readonly Mention[] | undefined;
}) {
  useLocale();
  const [reading] = useState(() => new Reading());
  const length =
    mentions.find(({ start, end }) => start < revealed && revealed < end)
      ?.end ?? revealed;
  const blocks = useMemo(
    () => reading.of(text, mentions),
    [reading, text, mentions],
  );
  // One flat list keyed by position, so a block that closes keeps its
  // elements in the page instead of being built again.
  const shown = useMemo(
    () =>
      blocks.map(({ start, end, element, upTo }) =>
        start >= length ? null : end <= length ? element : upTo(length),
      ),
    [blocks, length],
  );
  // Only blocks that could still grow read it, so no other renders.
  return <Writing value={writing || length < text.length}>{shown}</Writing>;
});
