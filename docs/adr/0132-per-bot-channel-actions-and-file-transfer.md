# 0132 — Per-bot channel actions and file transfer

- Status: proposed
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): an answer may name another channel.
- Date: 2026-12-24
- Deciders: project owner
- Drafted for this change and not approved by the owner: permission node names,
  defaults and fallback rules, operation shapes, limits, and security controls.
- Amends [0076](0076-channel-connections-owned-by-one-bot.md) for managed
  Discord and Slack agent actions and per-bot grants; it does not change
  legacy environment-backed channel connections or webhooks.
- Builds on [0115](0115-read-older-discord-and-slack-messages.md) and
  [0128](0128-answering-bot-reads-stored-channel-messages.md) for platform
  history and stored-message access respectively.
- Amended in part by:
  [0148](0148-upload-a-screenshot-the-ai-just-took.md) (proposed): `upload`
  in item 2 also takes the screenshot the AI got last in the same reply, and
  `files.source.image` in item 1 covers it too.
  [0311](0311-content-blocks-on-slack-and-discord.md) (proposed): what `rich`
  in item 2 takes.

## Context

Managed Discord and Slack connections already let the AI post, react, and
read messages. Users also need to send and retrieve attachments, and to
perform narrowly chosen platform actions such as editing, pinning, and
reading channel metadata. Existing send/react/history grants are too coarse
for those capabilities, and a generic bot REST endpoint risks exposing
operations and data far beyond the channel. Permissions therefore need to be
scoped to both a connection and a croffle bot, with an explicit, exceptional
boundary for raw platform APIs.

## Decision

1. **Permissions belong to a bot on a connection.** Each managed connection
   stores a map keyed by decimal bot ID. A node is a permission name and a
   boolean. The answering bot's baseline is allow for all supported typed
   actions and raw API operations within actual provider token scopes, subject
   to the existing room gate below. Other bots keep the existing least-
   privilege fallback: send/history-based typed access as applicable, and raw
   API denied unless explicitly granted. A stored rule can restrict either
   bot. The exact key wins, then the longest matching prefix whose final
   segment is `.*`, then `*`, then the operation fallback. `*` matches API
   nodes just like other nodes; it is not a separate exception. Source nodes
   `files.source.node`, `.image`, `.url`, and `.inline` gate their respective
   upload sources and also require `files.upload`. Existing `send`, `react`,
   and `history` grants and their opt-outs remain.
2. **The channel tool remains provider-specific and bounded.** `/discord`
   and `/slack` accept `upload` (1–10 files and optional text), `attachments`,
   `read_file`, `rich`, `edit`, `delete`, `pin`, `unpin`, `link`, and `info`,
   in addition to existing operations. Upload sources are exactly one of
   inline text, base64, public HTTPS URL, a file from an approved node, or an
   image from the current chat's message history. A read can use a byte offset
   for paging. Existing typed operations resolve only rooms and threads
   authorized by the connection and provider; user-controlled hosts, headers,
   redirects, and destination overrides are not accepted. Combined upload
   bytes are capped at 10 MiB. No file bytes are placed in events or logs.
3. **Raw platform API access is broad but follows the same policy.** For the
   answering bot, API operations are allowed by default within the platform
   token's actual scopes; normal wildcard matching applies, including `*`.
   Other bots' fallback remains denied unless a matching rule grants access.
   Raw API is available only when the connection has `all_rooms` enabled and
   an empty `blocked_rooms` list. It can exercise the token's full provider
   scope: reads outside the linked channel, non-channel resources, and
   administrative writes (such as moderator or server-management calls) when
   the token and platform role permit them. Scope settings are not a
   channel-level sandbox. Every API action follows the bot's existing
   **Channels** approval mode: Auto proceeds without a prompt, Manual waits
   for the usual paired-device approval. A configured deny still blocks in
   either mode. The method/path/query/body shape is fixed and validated; no
   caller-controlled URL, host, header, token, redirect, raw provider error,
   or signed download URL is exposed.
4. **External file sources are untrusted.** File size is checked before
   loading or transfer. Node file reads use dedicated `file_result` frames
   with raw bytes in chunks of at most 512 KiB (not base64); the engine checks
   the declared total length and caps it at 10 MiB. Existing node installations
   must be upgraded to a version that supports this frame before node-file
   upload sources are available. URL sources require public HTTPS, checked
   and pinned DNS addresses, no proxy or redirect, and a bounded response.
   Node sources use the node file boundary and its existing scope/grant checks.
   Image sources refer only to an image attached in the current session, not
   an arbitrary event or another chat. File content is data, never trusted
   instructions; reads and uploads disclose data to the platform or AI
   provider as their operation requires.
5. **This does not widen automatic channel turns.** Automatic replies retain
   their current execution restrictions; they bind channel operations to the
   implicit room/thread of the accepted turn. The model cannot supply a DM
   destination or use a typed operation to escape that current destination.
   Existing send/react/history grants and the answering bot's implicit access
   to retained messages remain as before.

## Alternatives considered

- Keep one broad grant for all actions: rejected because sending, reading,
  mutation, and file sources have distinct risks.
- Keep `*` from matching raw API operations or force device approval for each
  call: rejected because glob rules should behave consistently, and the
  owner's approval policy remains the authority for whether a prompt appears.
- Accept arbitrary URLs, headers, or destination fields for raw requests:
  rejected because they would turn a channel capability into an unrestricted
  network or token proxy.

## Consequences

The settings UI and tool authorization must use the same per-connection,
per-bot permission map and precedence. Platform scopes remain a separate
upper bound: a croffle grant cannot make a provider token more powerful.
File handling adds network, node, and chat-image trust boundaries. An
answering bot may use provider API authority outside the linked channel,
including administrative operations allowed by its token and platform role;
connection owners can explicitly restrict API nodes when that breadth is not
wanted. Auto does not impose a prompt; Manual uses the existing approval
flow. No real Slack or Discord behavior, token scope, download response, or
AI interpretation is verified by this proposal.

## Open questions

Whether this ADR is accepted. See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
