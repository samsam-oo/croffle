# 0058 — AI screen observation through Cua Driver

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20, after the agent's `/computer@7
  {"action":"screenshot"}` was refused, the owner asked to enable Cua
  Driver vision end to end (summarized; owner-directed): the AI must
  see the actual images, act, and check the result; the desktop, a
  window with its accessibility tree, zoom, and the existing inputs;
  no new VNC; the people's macOS viewer of
  [0051](0051-built-in-screen-on-macos-nodes.md) stays as it is.
  Everything else below (tool names, action shapes, limits, wire
  fields, events, and the refusal in typed chat) is drafted while
  implementing it and is not owner-approved.
- Supersedes, in part: [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md)
  item 2 ("exposes only six input actions and no screen capture", "any
  image the driver returns is dropped", `mcp --text-only` for every
  call, desktop `x`/`y` as screen pixels) and item 3 (the 131072-byte
  frame limit and an always-empty `data` on `result`), and the
  consequence "Actions are blind". The scope, grant, approval, and
  licensing rules of 0017 stand.
- Supersedes, in part: [0051](0051-built-in-screen-on-macos-nodes.md)
  item 3, "the AI agent gets no screenshots". Correction of its
  attribution: the owner directed only that the AI agent keeps Cua
  Driver while people use the built-in screen; "no screenshots" carried
  0017's blind actions forward and was drafted, not owner-directed.
  The agent still has no access to the built-in RFB stream or its
  takeover input; the rest of 0051 stands.
- Superseded in part by: [0069](0069-cua-driver-bundled-with-the-macos-node.md)
  (proposed), on macOS only: item 1's condition "an absolute
  `CROFFLE_CUA_DRIVER`"; there `croffle-node run --computer-use` with
  the bundled, signature-checked `/Applications/CuaDriver.app` also
  offers `computer` and `computer_observe`. The tools, limits, and
  approvals below stand.
- Amended in part by:
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (proposed):
  item 7, where each input or observation the engine really sent to a
  node also writes one `ai_screen` event naming only the turn and the
  node. The rest of this ADR stands.
- Amended in part by: [0079](0079-browser-for-bots-on-a-node.md)
  (proposed): item 5, where a `result` that answers the node tool
  `browser` may carry an image under the same rules. The rest of this
  ADR stands.
- Amended in part by:
  [0080](0080-ready-to-run-mac-bundle-with-cua-driver.md) (proposed):
  item 3, where with the signed macOS app inputs share one driver session
  that closes 20 seconds after the last input, with up to three tool
  calls, so Cua's AI cursor stays visible. It also corrects item 3 and
  the rejected daemon alternative: on macOS upstream's driver keeps a
  background service that outlives each call. The rest of this ADR
  stands.
- Amended in part by:
  [0086](0086-continue-work-in-the-same-window-and-tab.md) (proposed):
  items 1, 2, 4, and 8, where `get_window_state` may leave out its
  picture, inputs to one window use the pixels of that window's
  screenshot, and a picture that did not change is not sent to the model
  again. Its item 10 also shows the image the AI got to people in the open
  chat, live and without storing it, which the alternatives below had not
  chosen. The rest of this ADR stands.
- Amended in part by:
  [0153](0153-set-up-the-screen-with-the-node-on-a-mac.md) (proposed), item 5
  there: a failed picture answers with what to do next, and pictures are also
  limited in pixels. The rest of this ADR stands.

## Context

The agent's Cua Driver actions were blind: six desktop inputs through
`cua-driver mcp --text-only`, every image dropped, and no capture kind,
so the agent clicked by guesswork and could not check what happened. A
person could watch through the screen relay, the agent could not. Cua
Driver's own tools already capture the desktop (`get_desktop_state`),
list windows (`list_windows`), return a window's accessibility tree and
screenshot (`get_window_state`), and crop a window screenshot (`zoom`)
([upstream reference](https://cua.ai/docs/cua-driver/reference/mcp-tools/apps-windows-and-screen)).

Forces: the node link carried at most 131072-byte frames with text
only; older engines must not receive binary data they do not expect;
screenshots cannot pass croffle's text secret guard; images must reach
two different CLIs; and every Cua Driver call starts a fresh driver
process, while upstream `zoom` needs a `get_window_state` screenshot on
the same connection.

## Decision

1. **A separate observation tool (drafted).** The node offers a new MCP
   tool `computer_observe` `{action}` beside `computer`, under the same
   conditions: the effective `screen` scope and an absolute
   `CROFFLE_CUA_DRIVER`. Its actions, as the `type` field:
   - `screenshot` `{}` — the primary desktop (driver `get_desktop_state`);
   - `list_windows` `{app?}` — windows, optionally filtered by app name
     (at most 256 bytes); text only;
   - `get_window_state` `{pid, window_id}` — one window's accessibility
     tree (the driver's default Markdown tree, at most 250 elements)
     and its screenshot;
   - `zoom` `{pid, window_id, x1, y1, x2, y2}` — a crop of that window's
     screenshot, top-left to bottom-right in its pixels; the driver adds
     20 % padding and returns a JPEG at most 500 px wide.

   IDs are 1 to 4294967295, coordinates 0 to 16383; unknown fields and
   other driver tools, options, and file paths are refused. Old engines
   never call `computer_observe`, so they never receive an image.
2. **One frame for looking and acting (drafted).** Screenshots are
   capped at a long edge of 1280 pixels (`max_image_dimension`). `x`
   and `y` of `click`, `move`, and `scroll` are now pixels of that
   capped desktop screenshot, no longer screen pixels: the node runs a
   capped `get_desktop_state` first in the same driver session, and the
   driver maps the pixels back to the screen; a failed capture fails
   the input. A screen of at most 1280 pixels keeps its own pixels.
3. **Driver sessions (drafted).** Inputs keep `cua-driver mcp
   --text-only`; observations run `cua-driver mcp --legacy-mcp` (the
   driver's full tool surface with images). Each call is still one
   fresh process with at most two tool calls, 15 s in total, one at a
   time per node, stderr discarded, and `CROFFLE_*` removed from its
   environment. `zoom` first takes a fresh `get_window_state` of that
   window (screenshot only, capped) on the same connection; nothing is
   kept between calls. Text lines naming element tokens are dropped.
4. **Image rules (drafted).** A successful `screenshot`,
   `get_window_state`, or `zoom` carries exactly one PNG or JPEG of at
   most 4 MiB; its type is read from the bytes (signature and end
   marker), not from the driver's claim. A missing, extra, oversized,
   mislabelled, or undecodable image fails the call; so does a
   `get_window_state` without a screenshot (for example native
   Wayland). `list_windows` and failed calls never carry an image.
5. **Wire (drafted).** A `result` frame may set `data` to the raw image
   bytes, only for a successful observation; `text` stays the JSON-RPC
   response of at most 32768 bytes with tool text of at most 12 KiB.
   The WebSocket message limit on both sides becomes 4 MiB + 131072
   bytes; every other kind keeps its old limits. Both sides export
   `MAX_IMAGE`, `MAX_FRAME`, and `image_mime` and check the image again.
6. **Routing and approval (drafted).** Only the AI agent can observe.
   Through croffle's tool the agent sends `/computer[@<node>]` with
   `{"type":"screenshot"}` (also accepted: `{"type":"get_desktop_state"}`
   and `{"action":"screenshot"}`, both normalized to
   `{"type":"screenshot"}`), `{"type":"list_windows"}`,
   `{"type":"get_window_state",…}`, or `{"type":"zoom",…}`; the engine
   sends them as `computer_observe` and every other `type` as `computer`.
   Observations are in the bot's `computer` approval category like
   inputs ([0053](0053-approval-settings-per-bot.md)): automatic by
   default, an approval card with the exact action text when Manual.
   The device, node grant, and scopes are checked as for any action. The
   same text typed by a person in chat is refused `invalid` before
   anything reaches a node: there is no place to show the picture.
7. **Events and secrets (drafted).** The event log records the action
   (`ai_tool` or its approval) and then only the fixed result `Screen
   observed` or `Screen observation failed`, also for `list_windows`;
   engine faults (no node, scope, offline, an invalid image) stay the
   usual `error` fault code. No image, tree, or window text is stored
   in events or logged. The tool text the model receives passes the
   secret guard; the image does not and cannot.
8. **Delivery to the model (drafted).** Claude Code receives the text
   and the image as the `croffle` tool's MCP result (`image` block with
   its MIME type). Codex (pinned 0.179.0) receives a dynamic-tool
   result with the text and an `inputImage` data URL; in code mode the
   model must pass that URL to code mode's `image(…)` helper to look at
   it. The `croffle` command-line helper stays text-only.

## Alternatives considered

- Add capture kinds to the existing `computer` tool: not chosen; an
  older engine could then receive image frames it rejects, and inputs
  and looks would share one approval text without a visible difference.
- Use the built-in macOS RFB stream or VNC for the agent: rejected by
  the owner's direction (no new VNC; the people's viewer unchanged), and
  it would bypass Cua Driver's window and accessibility data.
- Expose arbitrary Cua Driver tools or arguments: not chosen; the node
  keeps a fixed, validated list and no file paths
  (`screenshot_out_file`).
- Base64 inside the JSON-RPC text: not chosen; it would blow the 32 KiB
  text limit and pass images through text handling and the guard.
- Keep a driver daemon or session between calls for `zoom`: not chosen;
  one fresh process per call keeps no state on the node.
- Show the images to people in chat or store them: not chosen; people
  have the live screen relay, and stored screenshots would hold
  whatever was on screen.

## Consequences

- With Cua Driver configured and `screen` granted, the agent can see
  the whole primary desktop and every listed window's accessibility
  tree, by default without asking. A screenshot can show anything on
  screen: passwords, tokens, mail, other people's messages. The secret
  guard sees only text, so such images go unfiltered to the AI vendor.
- Images persist outside croffle: in the provider's session transcript
  under the account's CLI profile (Codex `sessions`, Claude Code
  `projects`), resumed with that chat, and on the vendor's side under
  its own terms. Archiving a croffle chat does not remove them.
- Input coordinates changed meaning (capped screenshot pixels), and
  every pointer input now needs Cua Driver's screen capture permission
  too. Older agents' habits or saved prompts with screen pixels may
  miss on screens larger than 1280 pixels.
- A 4 MiB image is about 5.6 MB in base64, above Anthropic's documented
  5 MB per image; normal 1280-pixel captures are far smaller. Untested.
- A Codex model without image input gets a text placeholder instead of
  the image and no error.
- Engine, node, and wire change together; an old node lacks
  `computer_observe` (the agent's call fails), and an old engine never
  calls it, so it never receives an image. No real Cua Driver, desktop,
  provider call with an image,
  or Mac has been exercised.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether observations should get their own approval category, or stay
  manual by default, given unfiltered screenshots.
- Redacting or masking images before they leave the node, and showing
  people what the agent saw.
- Retention of images in CLI session transcripts.
- Displays other than the primary one, a 4 MiB limit versus vendor
  per-image limits, and native Wayland window capture.
