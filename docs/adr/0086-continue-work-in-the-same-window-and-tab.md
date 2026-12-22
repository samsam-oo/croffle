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
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Amends, in part:
  - [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) item
    2: inputs may name a window, no longer only the primary desktop;
  - [0058](0058-ai-screen-observation-through-cua-driver.md) items 1, 2,
    4, and 8: `get_window_state` without a picture, pixels of a window's
    screenshot for inputs to that window, and an unchanged picture not
    sent again;
  - [0079](0079-browser-for-bots-on-a-node.md) items 4 and 8: what the
    AI's `open` does when the page is already open, and which actions
    need a new look after the user had control; and
  - [0082](0082-one-screen-for-computer-and-browser.md) items 1 and 2:
    the view gains the switch for step pictures.

  Their texts are not rewritten beyond a note.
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
9. **Pictures of steps, for people only.** Under the live picture, for the
   computer and the browser, "Step screenshots in chat" is off by default,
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

Approvals and scopes do not change. In the event log, an input to a window
that ran has the `result` `Window input done` or `error: action failed`. A
refused action is an `ai_tool` with the action as written, for the browser
only `/browser@<node> <type>`, and then an `error` `conflict`; when the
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
- Engine and node must be updated together. An older browser node refuses
  `resume`, so the AI's `open` fails there, and an older desktop node
  refuses the window fields and `"screenshot":false`. Nothing falls back
  to the old behavior. An older engine works with a newer node as before.
- Whether a real model follows the guidance is not verified; it is not a
  control.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Which apps really take background input on a Mac, Windows, and Linux.
- Whether bringing a window to the front should become an action of its
  own with an approval of its own.
