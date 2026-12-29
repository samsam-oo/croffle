# 0294 — Diagrams in messages

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean):
  messages must also be able to draw things like flowcharts. Everything below
  is drafted by an agent and not approved individually.
- Amends in part: [0041](0041-chat-markdown-and-formatting.md) item 4
  (proposed), how a fenced `mermaid` block looks.
- Amended in part by: [0306](0306-one-chat-component.md) (proposed), only the
  plain text of chats between people in Consequences and the open question
  about it: they show Markdown and diagrams too.

## Context

AI models describe diagrams in Mermaid, a text notation, inside a fenced code
block. Chats showed that code. A message can come from anyone and from
anything the AI read, so drawing it must not run, load or link to anything
([0041](0041-chat-markdown-and-formatting.md)). The page's content security
policy also forbids inline styles, which Mermaid itself used to need, and is
not to be loosened.

## Decision

1. **What is drawn.** A complete fenced block marked `mermaid`, wherever chat
   Markdown shows. While it is still being written it shows as code. So does
   one that has an error, contains hidden characters, which only code spells
   out, or breaks a limit. No error text is shown.
2. **The renderer.** [Pele](https://pele.run) 1.13.0 (MIT, no dependencies),
   pinned. It draws the diagram types of Mermaid 12.1 as an SVG string without
   touching the page. It loads with the first diagram, not with the app.
3. **Isolation.** A worker draws, with links and images off. The page shows
   the result as an `<img>` with a `data:` address. Browsers run no scripts,
   load nothing and follow no links in such an image, and it needs no change
   to the policy.
4. **Limits.** 20,000 characters of source, 500 edges of a flowchart, 1 million
   characters of SVG, 10,000 px a side, and 10 seconds, after which the worker
   is stopped. The latest 50 drawings are kept while the app is open.
5. **Look.** The colors are design tokens and change with the theme without
   drawing again. Colors set in the source stay, with a label color that can
   be read on them. The font is the system's part of `--font-sans`: an image
   cannot use the page's own fonts.
6. **Size.** Pele fits the drawing to the width of the message and may turn a
   sideways flowchart downwards on a narrow one. If it is still wider, it
   shrinks to no less than 85%, else it scrolls sideways inside the message.
7. **Controls.** Pressing a diagram opens it in the same large view as
   images. One icon button swaps it for its code and back. "Copy message"
   copies the source as before.
8. **The AI.** One sentence in the guidance of app chats says that such a
   block is drawn there, but not in Discord or Slack.

## Alternatives considered

- **Mermaid 13.0.0** (MIT). It no longer needs a page either and drew the same
  samples under the policy. Not chosen: with every type it is 2.6 MB of script
  against 0.7 MB, it took longer, its spacing is wider, and this major version
  was 13 days old. It is the fallback if Pele is no longer maintained, since
  both read the same notation.
- **beautiful-mermaid 1.1.3** (MIT). Not chosen: no release since February
  2026, and it asks for a version of `elkjs` under EPL-2.0 alone, which does
  not fit AGPL-3.0-or-later.
- **SVG elements in the page.** It would have the app's fonts and text that
  can be selected. Not chosen: a message would decide what is in the page.
- **The app's fonts inside each image.** Tried: about 210 to 320 KB more per
  Korean diagram, and in some runs WebKitGTK drew the labels before the fonts
  were ready and never again.

## Consequences

- One more pinned dependency, to be reviewed on upgrade.
- Labels are in the system's font, not in Geist and Pretendard.
- A diagram's text cannot be selected or found by the browser's search. Screen
  readers hear what kind of diagram it is, and reach its text with
  **Show code**.
- The code shows until the diagram is drawn, so a message can change its
  height once. The chat follows its end as for any other growth.
- Chats between people show plain text, so also no diagrams.
- Checked in headless Chromium with the engine's policy, and in WebKitGTK.
  **Not verified:** a real iPhone, Mac, Windows or Android device, a screen
  reader, and whether AI models use the block when it helps.

## Open questions

- Whether the project owner accepts the drafted details.
- Whether chats between people should show Markdown at all.
