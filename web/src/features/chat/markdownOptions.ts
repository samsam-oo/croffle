import { gfmFromMarkdown } from "mdast-util-gfm";
import { cjkFriendlyExtension } from "micromark-extension-cjk-friendly";
import { gfmStrikethroughCjkFriendly } from "micromark-extension-cjk-friendly-gfm-strikethrough";
import { gfm } from "micromark-extension-gfm";

/**
 * How messages, and drafts of them, are read: CommonMark with GFM,
 * strikethrough only as `~~`, and `*` and `_` emphasis
 * and `~~` strikethrough that also open and close between punctuation and
 * adjacent Korean, Japanese, or Chinese text, as in `**Codex(코덱스)**야` and
 * `~~취소(cancel)~~했다`, which plain CommonMark and GFM leave as literal
 * marks. A later extension's constructs are tried first, so the CJK-friendly
 * strikethrough takes every `~~` before the one in `gfm`, and both refuse a
 * single `~`. The extensions hold no state of their own, so every message
 * shares them.
 */
export const MARKDOWN = {
  extensions: [
    gfm({ singleTilde: false }),
    cjkFriendlyExtension(),
    gfmStrikethroughCjkFriendly({ singleTilde: false }),
  ],
  mdastExtensions: [gfmFromMarkdown()],
};

/**
 * What a mention is parsed as, one per UTF-16 code unit: a letter, so no
 * character of a name, `*`, `_`, `|`, or `<` among them, reads as Markdown,
 * and the mention stays one run of text that marks around it cannot enter.
 */
export const PLACEHOLDER = "a";

/**
 * Whether the link written at `start` of `source` is in angle brackets as
 * code often is outside of code, such as `<std::string>` or `<xs:element>`,
 * which reads as an address too.
 */
export function looksLikeCode(
  url: string,
  source: string,
  start: number | undefined,
): boolean {
  return (
    start !== undefined &&
    source[start] === "<" &&
    !/^(?:mailto|tel):|:\/\//iu.test(url)
  );
}
