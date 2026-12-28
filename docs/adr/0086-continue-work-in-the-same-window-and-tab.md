# 0086 — Continue work in the same window and tab

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner reported that a bot opened a new window
  and repeated a search after the owner had switched to another window
  during its work, and then approved the assistant's proposed
  improvements (summarized). Owner-approved with them, as direction:
  - a bot goes on in the window, tab, and progress it already has;
  - input goes to a window in the background where that is supported;
  - the accessibility tree comes first and images only as needed, without
    sending the model the same screenshot twice; and
  - pictures of major steps in the chat are optional and off by default.
- Drafted for this change and not approved by the owner: everything else
  below, namely the fields, the rules for a stale look, `resume`, what
  counts as the same tab, when a step picture is taken, its limits, and
  the labels.
- Revised on 2026-12-22, while still a draft that is not accepted, after
  the owner asked for no checkbox and, when the AI takes a screenshot, for
  that one to be shown with the message in the chat (summarized from
  Korean). Item 10 is new and replaces item 9, whose text is kept. The
  owner did not choose how the picture reaches the page: the WebSocket
  without replay, the message format, the place at the exact call, the
  limits, and keeping pictures only in the page's memory are drafted.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part:
  - [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item
    2: inputs may name a window, no longer only the primary desktop;
  - [0058](0058-ai-screen-observation-through-cua-driver.md) items 1, 2,
    4, and 8: `get_window_state` without a picture, pixels of a window's
    screenshot for inputs to that window, and an unchanged picture not
    sent again; and item 6, its rejected alternative, and the same
    statement in [0071](0071-nodes-in-settings-and-a-floating-screen.md)
    only where they say that people are never shown the AI's screenshots
    (item 10 here);
  - [0079](0079-browser-for-bots-on-a-node.md) items 4 and 8: what the
    AI's `open` does when the page is already open, and which actions
    need a new look after the user had control; and item 6: a screenshot
    also reaches the open chat (item 10 here); and
  - [0082](0082-one-screen-for-computer-and-browser.md) items 1 and 2:
    the view gains the switch for step pictures. Since the revision it has
    none, and those items stand as written.

  Their texts are not rewritten beyond a note.
- Amended in part by:
  [0148](0148-upload-a-screenshot-the-ai-just-took.md) (proposed): for items
  4 and 5 the engine keeps, for that one reply, the last picture the AI got
  instead of only its digest, so that the AI can upload it to Discord or
  Slack; and [0157](0157-show-a-screenshot-the-ai-just-took-in-the-chat.md)
  (proposed): for item 10 one that the AI sends with `/images` is also stored
  as a chat image. The rest stands.
- Superseded in part by:
  [0154](0154-ai-screenshots-inside-their-tool-call.md) (proposed; directed
  by the user on 2026-12-24), only in item 10 where a picture shows: inside
  the opened tool step, or under a closed line in the approval card, and no
  longer below a closed list. Delivery, limits, and how long a page keeps
  pictures stand.
- Amended in part by: [0261](0261-browser-answers-that-show-the-page.md)
  (proposed), only item 4 for the browser: on Auto the page shown after an
  action counts as the new `snapshot`, and more actions need one.
- Builds on: [0012](0012-security-principles.md) and
  [0053](0053-approval-settings-per-bot.md) (scopes and approvals,
  unchanged).

## Context

Desktop input went to whatever was in front. When the user switched to
another window while a bot worked, the bot's next click or key had no
window to go to, and the bot could not tell its own window from the
user's. Nothing told it to look for the work it had already begun, and
`/browser` `open` always loaded the page again, also when a tab was
already there.

Every look at a window also carried a screenshot, needed or not, and the
same picture could reach the model twice in a row. Nothing takes pictures
for the model on a timer, and that stays so: the moving picture in
"Screen" is the live view for people.

## Decision

1. **Input to one window.** `click`, `scroll`, `type`, `key`, and
   `hotkey` take `pid` and `window_id`, always both, each an integer from
   1 to 4294967295:

   `{"type":"click","pid":42,"window_id":9,"x":10,"y":20}`

   The node asks Cua Driver for background delivery to that window. `x`
   and `y` are pixels of that window's `get_window_state` screenshot, not
   of the desktop or a zoom; before a click or scroll the node takes that
   capture again in the same driver session, so that the driver can map
   them. Without the two fields an input goes to the desktop as before,
   and `move` works only there.
2. **No way around a refusal.** Not every app or system takes input in the
   background. When the driver refuses, the action fails, and its text says
   that nothing was sent. croffle does not send the input again, bring the
   window to the front, or fall back to the desktop. The driver's own text
   is replaced by a fixed one with at most its error code, because it can
   name other windows and the event log keeps results. No field asks for the
   foreground. The guidance tells the AI not to go around it with a
   desktop input or a shell command, and to ask the user instead.
3. **The tree without a picture.** `get_window_state` takes an optional
   `"screenshot":false` and then answers only the accessibility tree.
   Left out, it answers the tree and one image as before.
4. **Look before acting.** The engine refuses an AI input whose target the
   AI has not looked at in the same reply:
   - An input to a window needs `get_window_state` of that window, as the
     last window looked at on that node and at most 120 s ago or since its
     last input that worked. The tree alone is enough for `type`, `key`,
     and `hotkey`, which can follow each other without another look.
   - `click` and `scroll` in a window also need that window's own image, at
     most 120 s old, taken after the last input and after any image of the
     desktop or another window. So each one needs a new image.
   - A desktop input, `move` included, needs a `screenshot` at most 120 s
     old. Any input or look at a window uses it up. Only the reply's very
     first action on that node's screen may be a desktop input without one.
   - In the browser, `click` and `fill` need a new `snapshot` after the AI
     went to another page or tab, reloaded, got `conflict`, or had an
     action in the page fail. `new_tab` is never refused for this.

   A failed look or input makes the window's look stale. A refused action
   reaches no node and asks for no approval: the AI gets `error: conflict.
   Nothing was sent.` and what to look at. With approvals set to Manual,
   the node is chosen before asking, and the look is checked again after
   the approval, so an approval that comes too late ends in `conflict` too.

   The answers to `list_windows` and `screenshot`, to a failed look, and to
   some refusals name the window the AI worked in, by its numbers. After
   the user had control of the browser, the next look names the index the
   AI's tab had. For all this the engine keeps numbers, times, and one
   image digest in memory for that one reply, never a title, an address,
   text, or a picture. Inputs that a person types in chat are not covered.
5. **No picture twice in a row.** A picture that is byte for byte the last
   one the AI got in the reply, from the same window, desktop, zoomed
   region, or browser tab, is replaced by a note, however often it is
   asked for; the text always comes fresh. Once another picture came in
   between, it is sent again.
6. **`open` goes back to an open page.** The AI's `/browser` `open` first
   looks for a tab of the bot at exactly that address, query and fragment
   included, the active tab first. It shows that tab as it is, without
   loading it again. Without one it loads the address in the active tab as
   before. The engine sends the AI's `open` to the node as an action of
   its own, `resume`, and the answer says with `resumed` which of the two
   happened. `new_tab` always opens another tab, and the address field in
   the app always loads. Answers to actions name the active tab by `index`
   and by `tab`, an ID that no other tab gets while that browser runs.
7. **After the user had control** of the browser, every action but
   `snapshot`, `read`, `screenshot`, and `tabs` answers `conflict` until
   one of those four has worked, now also `open` and `new_tab`.
8. **Guidance.** The built-in skill and the tool's description tell the AI
   that the window in front is not its target just because it is in front;
   to look with `list_windows` or `tabs` before it opens a page or repeats
   a search, and to go on where the page, the task, and the account match;
   to start with the tree and take a picture only when needed; to ask
   before it takes the foreground while the user works elsewhere; and
   never to save process, window, or tab numbers in documents.
9. **Pictures of steps, for people only (replaced by item 10; kept as
   first drafted).** Under the live picture, for the computer and the
   browser, "Step screenshots in chat" is off by default,
   with the note "May show private content. Never saved." While it is on,
   the app keeps a small picture of the live view when an action of the
   bot in the screen shown has its result, and when the reply ends. It
   takes none for a failed or cancelled action or a replayed event, on a
   timer, while the user has or takes control, or while the page is hidden
   or the view is not live, and it skips pictures that are nearly black or
   nearly the same as an earlier one of that reply.

   The chat shows them as "Step screenshots", at most the newest 12, and
   a click enlarges one. They are JPEGs of at most 1280 pixels on the long
   edge in the memory of that page: never stored, never sent to the
   engine, a node, or a model, and not the AI's own screenshots. "Turn
   off", clearing the box, leaving the chat, a reload, and closing the
   page delete them and turn the choice off. "Stop preview", a view that
   closes by itself, and a hidden page only stop new ones.
10. **The AI's own screenshots in the chat (owner-directed; delivery
    drafted).** Every image the AI gets from `/computer` (`screenshot`,
    `get_window_state`, `zoom`) or `/browser` (`screenshot`) also shows in
    the open chat, at the tool step or approval of exactly that call, and
    a click enlarges it. There is no checkbox, notice, or "Turn off", and
    "Screen" need not be open: nothing is copied from the live view, taken
    on a timer, or taken when an action or reply ends. A failed call and a
    picture left out by item 5 show nothing.

    `GET /api/sessions/{id}/screenshots` is a WebSocket with the
    authentication of the screen relay (0017): `croffle.v1`, a first
    `Authenticate` with an active device key and cursor `0`, never a key
    in the URL. The engine answers with the binary message `ready` and then
    sends one binary message per picture:

    | Bytes | Content |
    |---|---|
    | 0 to 7 | the cursor of the call's `ai_tool` or `approval_requested` event, a positive signed 64-bit big-endian integer |
    | 8 | `0` for a computer, `1` for a browser |
    | 9 to the end | the unchanged PNG or JPEG, at most 4 MiB |

    A picture is sent once its result is recorded, only while it is new,
    and only to sockets of its chat. Before each one the engine checks
    again that the call belongs to that chat, that the app may see the
    chat ([0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)),
    and that the device is active. There is no replay, and nothing is
    added to `/ws`, the event log, the history, or the database. At most
    8 pictures wait in the engine's memory for all open chats together,
    and none is copied while no chat is open; a page that falls behind
    misses the oldest.

    The page is connected only while it is visible and the chat is open.
    It accepts only messages of this form, tries a lost connection at most
    three times in a row, and shows no error when it fails, also with an
    engine that lacks the route. It keeps the newest 12 pictures in
    memory, also while hidden, until the chat is left, the page is
    reloaded, or the device is unpaired. When a list of tool calls is
    closed, their pictures stand below its line.

Approvals and scopes do not change. In the event log, an input to a window
that ran has the `result` `Window input done` or `error: action failed`. A
refused action is an `ai_tool` with the action as written, for the browser
only `/browser <type>` or, on a node, `/browser@<node> <type>`, and then an
`error` `conflict`; when the
approval came too late, `approval_approved` and then `error` `conflict`.

## Alternatives considered

- Bring the target window to the front before each input: rejected; it
  takes the screen away from the user, which started this change.
- Fall back to desktop input when the background is refused: rejected; it
  would type into whatever the user has in front.
- Remember windows and tabs across replies or in the database: not
  chosen; the numbers go stale, and what is on screen says where the work
  stands.
- Match an open tab by site or without its query: not chosen; it could
  take the bot to another search or another item than the one it asked
  for.
- Element tokens of Cua Driver as targets: not chosen; they are dropped as
  in 0058.
- Send the model a picture at a fixed interval: rejected; it costs tokens
  and sends more of the screen to the AI vendor without need.
- Put the AI's own screenshots into the chat, or keep pictures on the
  engine: not chosen; they would be stored with whatever was on screen.
  Since the revision the first is chosen, without storing them (item 10).
- For item 10, send the pictures over `/ws` or store them as events: not
  chosen; events are kept, replayed to every device, and limited to 64 KiB
  per message.

## Consequences

- The user can keep working in another window while a bot works in its
  own, where the app and system allow it. Elsewhere the bot has to ask,
  and a task may stop there.
- Known from the source of Cua Driver 0.78.0, not tried: macOS refuses
  minimized or hidden windows, windows on another Space, and a locked
  screen, and some toolkits do not take background clicks or scrolling.
  On Linux, Wayland refuses background keys, and Chromium and GTK apps
  often do. The driver can also report an input as sent that it could not
  confirm, so the bot has to look again.
- A click is placed by the window's size at that moment. If the window was
  resized after the AI's last picture, the click can land elsewhere in the
  same window.
- Each click or scroll in a window costs one more capture on the node,
  which is dropped there and not sent on.
- The first desktop input of a reply can still go to whatever is in front,
  when the AI did nothing on that node's screen before it. A node that
  cannot look takes only that one input per reply.
- Each desktop input after that, and each click or scroll in a window,
  needs a picture of its own, which is slower and can send more pictures to
  the AI vendor than before.
- An AI that lost an earlier picture, for example because its CLI shortened
  the conversation, does not get the same one again until the picture
  changes or another one came in between.
- A screen that changes a little, such as a clock or a blinking cursor,
  gives another picture, which is sent.
- A page that changed its address on its own is not found by `open` and
  loads again; the bot has to find it with `tabs`. A page found again may
  show old content until it is reloaded.
- Engine and node, or engine and browser service (0079), must be updated
  together. An older browser on a node refuses
  `resume`, so the AI's `open` fails there, and an older desktop node
  refuses the window fields and `"screenshot":false`. Nothing falls back
  to the old behavior. An older engine works with a newer node as before.
- Whether a real model follows the guidance is not verified; it is not a
  control.
- The AI's screenshots now reach every paired device that has the chat
  open, unfiltered and in full size, with whatever is on them. croffle
  stores none, but anyone who sees or controls that page can copy them.
- A device that opens the chat later, reloads, or was hidden, offline, or
  behind at that moment does not see those pictures; the step stays without
  one. A tool step alone therefore does not tell whether the AI got a
  picture.
- The 4 MiB limit counts a picture's original bytes. Twelve of them are up
  to 48 MiB of original bytes in a page; as base64 `data:` URLs they take
  about a third more, up to 64 MiB, and the decoded pictures the browser
  shows take more on top. The 8 pictures waiting in the engine are up to
  32 MiB of original bytes, besides what each connection is sending.
  Normal captures are far smaller.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Which apps really take background input on a Mac, Windows, and Linux.
- Whether bringing a window to the front should become an action of its
  own with an approval of its own.
