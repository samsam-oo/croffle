# 0041 — Chat Markdown and formatting tools

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the project owner asked (owner-directed, not
  drafted defaults) for Markdown rendering in chat messages, formatting
  tools such as Bold with a tooltip, slightly smaller default text, and
  a right-click in the message field that shows the tools. Everything
  else below (sizes, the set of tools, how the tools open and close, the
  parser, link and HTML rules, copy and quote, and styling) is drafted
  for this change and not approved by the owner.
- Amended in part by: [0059](0059-phone-chat-in-the-visible-screen.md)
  (proposed), only item 1 below the `sm` breakpoint: ordinary messages
  there are `text-lg` (16px). The rest of this ADR stands.
- Amended in part by: [0300](0300-calm-floating-chat-layout.md) (proposed),
  only item 1 from 64rem up: messages there are `text-sm` (13px).
- Amended in part by: [0293](0293-links-that-open-from-the-app.md)
  (proposed), only which links item 3 allows: `mailto:`, `tel:` and app
  schemes that are not refused become links too.
- Amended in part by: [0294](0294-diagrams-in-messages.md) (proposed), only
  item 4 for fenced `mermaid` blocks, which show as diagrams.
- Amended in part by: [0306](0306-one-chat-component.md) (proposed), only
  where it applies: chats between people show Markdown and have the formatting
  tools too.

- Amended in part by [0378](0378-scroll-and-navigation-without-surprises.md)
  (proposed), item 4: wide and tall tables scroll inside a bounded box; the
  copy button stays outside the scrolling cells.

## Context

Chat messages were shown as plain text with hidden characters spelled
out. Replies from the AI CLIs are written in Markdown, so lists, code,
and emphasis arrived as raw markers. Message text is untrusted: it comes
from the user, the AI, and anything the AI read, so rendering it must
not run, load, or hide anything ([docs/security.md](../security.md)).
The dense type scale of [0013](0013-design-system.md) and the tonal,
borderless direction of [0024](0024-tonal-chat-app-design.md) apply.
The owner found the text too large and wanted the formatting tools out
of the way until asked for.

## Decision

1. **Sizes (owner-directed: slightly smaller; values drafted).** The
   body of ordinary user and bot messages is `text-base` (14px). The
   message field keeps the `Textarea` default: 14px, and the existing
   16px on touch screens so mobile browsers do not zoom in on focus.
2. **What renders (owner-directed: Markdown; scope drafted).** Ordinary
   user and bot messages, live, streaming, and replayed, render
   CommonMark with GFM (tables, task lists, `~~` strikethrough only,
   autolinks), parsed with `mdast-util-from-markdown`, `mdast-util-gfm`,
   and `micromark-extension-gfm` at pinned versions and built directly
   as React elements: no HTML string and no `dangerouslySetInnerHTML`.
   Line breaks inside a paragraph stay visible. Headings are styled
   paragraphs and add nothing to the page outline. Commands, approvals,
   tool calls and their output, and external channel messages stay
   literal text.
3. **Inactive content (drafted).** Raw HTML, images, footnotes, and
   link definitions are shown as the source text they were written as,
   so nothing runs, loads, or disappears. A link becomes a link only for
   an absolute `http` or `https` URL without user name, password, or
   hidden characters; it opens in a new tab with `noopener noreferrer`.
   Any other link shows as its source. Hidden characters are spelled out
   in every text, including code (for example U+200B).
4. **Styling (drafted).** Bold and headings are semibold and italic
   slanted; weight and slant synthesis is turned on only for these chat
   Markdown styles, since no italic face ships and Korean often has no
   face that heavy, and stays off everywhere else. Inline code, code
   blocks, quotes, and table headers and alternate rows use tonal
   `current`-color fills, not decorative borders or rules. Wide code
   blocks and tables scroll inside the bubble.
5. **Formatting tools (owner-directed: tools like Bold with a tooltip;
   set drafted).** The composer has Bold `**`, Italic `*`, Strikethrough
   `~~`, Inline code `` ` ``, and Quote `> ` for the selection, each with
   a tooltip naming it and any shortcut, on hover and keyboard focus.
   Applying a tool toggles it, keeps the selected text selected, and
   keeps focus in the field. Ctrl+B or ⌘B is bold and Ctrl+I or ⌘I
   italic, also while the tools are closed; input method composition is
   left alone.
6. **Opening the tools (owner-directed: right-click; the rest
   drafted).** The tools are hidden at rest. They open at a right-click
   in the message field, at Shift+F10 or the context-menu key there, or
   from a small "Formatting" button shown only on touch screens. Using a
   tool closes them; Escape or a press outside also closes them. Focus
   and the selection return to the field. The message field is the one
   text field whose right-click does not open the browser's own menu;
   there, Shift+right-click and a touch long-press still open it, and
   other fields and selected message text keep it.
7. **Source preserved (drafted).** The tools only edit the draft: it is
   sent exactly as typed, and nothing changes on the wire or in the
   engine. The "Copy message" and "Quote reply" quick actions use the
   source Markdown with hidden characters spelled out; Quote reply puts
   each line behind `> ` followed by a blank line, so the reply typed
   after it does not join the quote.

## Alternatives considered

- `react-markdown` or a Markdown-to-HTML library with a sanitizer: not
  chosen (drafted); building React elements from the syntax tree leaves
  no HTML to sanitize and keeps every node's rendering explicit.
- Rendering HTML or images that look safe: not chosen (drafted); either
  can track, mislead, or load content from a message the user did not
  write.
- An always-visible toolbar: not chosen; it took space the owner wanted
  back, and the owner asked for right-click.
- A rich-text (WYSIWYG) editor: not evaluated; the draft must stay the
  text that is sent.

## Consequences

- Three parser packages join the web client's dependencies and must be
  kept pinned and reviewed on upgrade.
  Implementation note: two more, `micromark-extension-cjk-friendly` and
  `micromark-extension-cjk-friendly-gfm-strikethrough`, also pinned,
  join them so `**` and `*` emphasis and `~~` strikethrough next to
  Korean and other CJK text work even with punctuation inside, as in
  `**Codex(코덱스)**야` and `~~취소(cancel)~~했다`. Strikethrough still
  takes `~~` only; a single `~` stays literal. They only change where
  emphasis and strikethrough can open and close; the rules above for
  links, HTML, code, hidden characters, and source text are unchanged.
  This is an implementation detail, not a new decision.
- A streaming reply is parsed again each time its text changes; very
  long replies cost more to render.
- A link's text may differ from where it goes; only the scheme, user
  information, and hidden characters are checked, not the destination.
- Synthesized bold and italic look coarser than real faces in some
  scripts.
- In the message field, a plain right-click no longer offers the
  browser's own menu (for example spelling suggestions); it takes
  Shift+right-click. Keyboard paste and the other fields are unaffected.
- Implementation note (2026-12-22): Strikethrough, Inline code, and Quote
  now have key combinations too, besides those for Bold and Italic in
  item 5. They are listed under "Keyboard shortcuts" in
  [CONTEXT.md, Current status](../../CONTEXT.md#current-status).
- The engine receives the draft's source text as before; nothing is
  converted or forwarded, and ordinary chat still never reaches an
  external channel.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
