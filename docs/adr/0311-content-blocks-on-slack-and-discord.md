# 0311 — Content blocks on Slack and Discord

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29: on Slack and Discord, provide the use of
  content blocks.
- Drafted, not approved individually: everything else below, including which
  blocks are refused, the required `text` on Slack, and when the AI is told to
  use blocks.
- Amends in part [0132](0132-per-bot-channel-actions-and-file-transfer.md)
  item 2: what `rich` takes. The permission `messages.rich` and its defaults
  are unchanged.
- Extends the reading of alerts in
  [0097](0097-open-defaults-and-live-context-in-channels.md) and
  [0115](0115-read-older-discord-and-slack-messages.md) to Discord components.

## Context

`rich` existed, but the AI was only told that it takes "provider JSON payload",
so it had no format to use. Discord's newer components were refused; only
embeds were possible. A message of another bot that consists of components was
read as empty.

croffle handles no clicks in Discord or Slack. A button or menu that needs one
would do nothing.

## Decision

1. **Discord components.** `rich` takes `components` or `embeds`, never both.
   With `components` the engine sets the flag `IS_COMPONENTS_V2`, under which
   Discord refuses `content`. A `text` is therefore sent first, as a Text
   Display. No mention notifies anyone, as before.
2. **Slack.** `blocks` and `attachments` as before, but `blocks` now need a
   `text`. Notifications and screen readers tell it instead of the blocks, so
   without one the request is `invalid`.
3. **Only links can be clicked.** Refused on Discord: anything with a
   `custom_id` and buttons without a `url`. Refused on Slack: in `actions` and
   as `accessory` anything but buttons with a `url` (an `accessory` may be an
   image), and `input`, `context_actions`, and `auth_provider` blocks. This
   holds at any depth. Slack also reports clicks on link buttons; the engine
   acknowledges such an event like any other it does not use.
4. **No mass mentions,** at any depth: on Slack also as rich text and with a
   label, on Discord in components and their `text`.
5. **Checked before approval.** Items 1 to 4 and the limits of 50 Slack blocks
   and 40 Discord components are checked before a paired device is asked. All
   other limits are left to the platform. If it refuses the payload, the AI
   gets `invalid`, not `unavailable`, without the platform's reason.
6. **What the AI is told.** The guides `slack` and `discord` have one example
   to copy, the main limits, and when to use blocks: status reports,
   comparisons, lists with links. The text sent with every channel answer has
   two sentences on it.
7. **One short line after it.** In an answer to a channel message the reply is
   posted as well. The AI is told to keep it to one short line that repeats
   nothing, also after `upload`.
8. **Reading.** Discord messages with components are read as their text,
   including the descriptions in galleries and the labels of lists to unfold,
   but no buttons. Whose messages are read is decided by the same rules as for
   embeds.

## Alternatives considered

- **Deriving the Slack `text` from the blocks.** Not chosen: the AI knows the
  point of the message, and the first block is often only a title.
- **Handling clicks.** Not part of this; it needs a way to tie a click to a
  person, a bot, and its approvals.
- **A shared format for both platforms.** Not evaluated in depth. It would hide
  what each platform can do, and models know the platforms' own formats.
- **Ending an answer without a reply after `rich`.** Not chosen: the engine has
  no such way, and an answer without text is a failure today.
- **Checking all limits in the engine.** Not chosen: they change, and the
  platform checks them anyway.

## Consequences

- A Slack request with `blocks` but no `text`, which was sent before, is now
  refused.
- Whether the reply stays short is up to the model; the engine does not
  enforce it.
- What `rich` posts is not kept in croffle's own record of the conversation, as
  with `upload`. A follow-up question about it needs the platform's history.
- On Slack a mention of one person or a user group in a block notifies them, as
  before.
- `edit` turns a Slack message with blocks into plain text, and Discord refuses
  it for a message with components.
- Checked against local mock servers only, not against real Slack or Discord.

## Open questions

- Whether the owner accepts the drafted details, above all the required `text`.
- Whether Slack shows a warning beside a clicked link button while
  **Interactivity** is off for the app.
