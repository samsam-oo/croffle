# 0035 — Screen with the open conversation

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Supersedes, in part: [0027](0027-conversation-first-workspace.md)
  item 3, only the "Screen" entry in the bot list, its "Back to bots",
  and focus returning to that entry; and item 2, only where the screen
  panel is a third column whether or not a bot is open. Amends item 7:
  the preview belongs to the open conversation. The rest of 0027 stands;
  its text is unchanged and keeps the list entry as history.
- Builds on: [0013](0013-design-system.md) (the right panel for the
  bot's screen), [0018](0018-m4-app-client-shell-and-device-credentials.md)
  item 5 (preview, takeover, one viewer per node), and
  [0017](0017-m3-self-hosted-nodes-and-computer-use-licensing.md) (nodes,
  grants, and the screen relay); none of their decisions change.
- Note: on 2026-12-20 the owner questioned why Screen sat in the bot
  list (summarized). That feedback is about where Screen is placed; it
  decides no per-bot screen isolation and no mapping of bots to nodes.
  Moving Screen out of the list and into the open conversation, the
  header button, its labels and focus, the panel only with a bot, and
  the preview reset are drafted for this change and not approved by the
  owner.
- Note (2026-12-20, later): the proposed
  [0040](0040-account-and-model-for-this-chat.md), after the owner
  asked to remove the AI switch from the chat header, amends item 2
  only in that the "Screen" button no longer sits beside an AI status;
  the button and its behaviour are unchanged. The text below is
  unchanged.
- Amended in part by: [0047](0047-chat-explorer-and-group-chats.md)
  (proposed), where items 2 and 4 speak of the open bot: preview,
  takeover, and the chosen node start over per chat, so opening any
  other chat, even of the same bot, closes the viewer, and a group
  chat's panel serves its lead; on narrow screens "Back to bots" is
  "Back to chats" and returns focus to the chat's row. The rest of this
  ADR stands.
- Superseded in part by:
  [0071](0071-nodes-in-settings-and-a-floating-screen.md) (proposed):
  items 2, 3, and 5, where Screen is a pane or a column with the nodes,
  their grants, and "Add node". "Screen" in the chat header, now at
  every width, opens a floating screen over the chat, and nodes are
  managed in Settings → Connections → Nodes. Item 1 stands, and so does
  item 4's rule that a preview belongs to the open chat and no viewer
  runs out of sight. The text below is unchanged.

## Context

On a narrow screen the bot list ended with a "Screen" entry beside the
app controls, so Screen looked like a place of its own instead of part of
a bot. The engine has no per-bot screen: nodes, their grants, and the
screen relay are engine-wide. A node action from any bot goes to the
named node or the only eligible one, the relay allows one viewer per node
across every device, and per-bot node sessions are not implemented
([CONTEXT.md](../../CONTEXT.md#current-status)). So only the app's view
can follow the open conversation.

## Decision

1. **No Screen in the list (drafted).** The bot list holds the
   bots, the pending decisions, and the app controls, but no Screen
   entry or node summary.
2. **Narrow screens (drafted).** The open conversation's header has a
   quiet monitor button named "Screen", beside the AI status, that opens
   the screen panel for that bot. The panel's back arrow, "Back to chat",
   returns to the same conversation with focus on that button. The chat's
   "Back to bots" returns to the list with focus on the bot's row. The
   chat stays mounted, so its draft and scroll position remain.
3. **Wide screens (drafted).** The screen panel stays beside the open
   conversation as before. Without a bot there is no screen panel.
4. **Preview per conversation, on this device (drafted).** Preview,
   takeover, waiting for a node, and the chosen node belong to the open
   conversation in page memory. Opening another bot starts over at the
   idle monitor and closes any viewer; nothing carries over and nothing
   is remembered per bot. Leaving the narrow screen panel closes its
   viewer too; no live viewer stays mounted out of sight.
5. **Shared nodes (unchanged).** Every bot's panel lists the same nodes
   with the same grant controls and "Add node"; a grant changed there
   applies to every bot and device. No engine, wire, API, authorization,
   pairing, or credential change.

## Alternatives considered

- Keep the list entry: not chosen; the owner questioned it.
- Per-bot nodes or screens in the engine: not chosen; that is the
  unimplemented per-bot node session, a protocol and authorization change
  outside this fix.
- Keep a viewer running while the panel is hidden or another bot is
  open: not chosen; it would show one bot's view under another and hold
  the node's only viewer slot unseen.
- Remember a node choice or preview per bot: not evaluated in depth;
  starting over is simpler and stores nothing.

## Consequences

- On a phone Screen is reached only from an open chat.
- Switching bots or leaving the narrow panel ends a preview or takeover;
  the user presses Preview again.
- The panel follows the conversation, but what it shows does not depend
  on the bot: the same nodes and screens appear for every bot. It is not
  an isolation boundary.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether and how bots should be bound to nodes (one node per bot, a
  per-bot session on a shared node, or neither) so that each bot has
  its own screen. Nothing binds them today, and this ADR does not
  decide it.
