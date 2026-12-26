# 0133 — Explicit MEMORY and SOUL changes from channel turns

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- Owner direction, 2026-12-24: allowed humans in Discord or Slack may
  explicitly ask the answering bot to remember something in its MEMORY or
  change its own SOUL identity; USER profile use is independent.
- Drafted for this change and not approved by the owner: gating, tool behavior,
  visibility, and how an explicit request is distinguished from ordinary chat.
- Amends [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)
  and [0129](0129-open-memory-and-full-context-by-default.md) only where they
  describe channel memory as read-only context. Their other rules remain.
- Superseded in part by:
  [0144](0144-discord-learning-without-account-linking.md) (proposed,
  owner-directed): the bot may remember something without an explicit request
  (item 1), and answered exchanges in Discord feed automatic learning (item
  3). The switches and approvals stand. The text below is unchanged.
- Builds on [0060](0060-one-user-profile-shared-by-every-bot.md) and
  [0129](0129-open-memory-and-full-context-by-default.md).

## Context

Managed channel answers can use MEMORY and USER profile context, and allowed
humans can use app tools, subject to connection and bot settings. Treating
channel memory as read-only prevents a person from explicitly asking the bot
to remember a durable fact in its own MEMORY. USER is a distinct, shared
profile and must remain independently switchable. Automatic capture from
channel text would make ordinary or malicious messages persistent without a
clear request.

## Decision

1. **Explicit requests may update the answering bot's MEMORY or SOUL.** An
   allowed human may directly ask it in Discord or Slack to remember a fact in
   the bot's own MEMORY, or to change its bot identity/name in SOUL. For
   example, "이제 네 이름은 벨이야" or "기억을 바꾸라고" is an identity
   change request, not a Discord/Slack account rename. The answering bot uses
   its normal `/doc` app tool; SOUL changes take effect in subsequent turns.
   Writes follow the actual document access and configured approval mode,
   with no additional channel-specific confirmation.
2. **MEMORY and USER remain independent.** The connection's MEMORY opt-out
   blocks both providing MEMORY context and writing to that bot's MEMORY from
   the channel. The USER-profile opt-out only blocks reading or writing the
   shared USER profile; it does not block an otherwise permitted explicit
   write to the answering bot's MEMORY or SOUL. Turning off app tools blocks
   these document actions. Room-specific memory settings apply to that room,
   and direct messages follow the connection-wide rule.
3. **No automatic capture.** Ordinary channel messages, the transcript, and
   content merely read during a turn are never saved to MEMORY by automatic
   capture or background learning. The model is instructed to write only when
   the human explicitly asks it to remember or change its identity; this is a
   request boundary, not a semantic guarantee against prompt injection. The
   bot's MEMORY/SOUL changes are durable and may affect later answers,
   including answers in other rooms where the document is used.
4. **Existing access rules still apply.** Only a human whose connection access
   and answer triggers permit a turn can request this. Platform bots and
   webhook senders do not gain app tools. A document write remains subject to
   the bot's normal document checks and configured `soul` approval policy; no
   connection can use the feature to modify another bot's MEMORY or SOUL.
   The assistant's answer may disclose the changed fact to people who can read
   the channel, so users should review channel membership and document settings.

## Alternatives considered

- Keep channel turns read-only: rejected because the owner wants explicitly
  requested changes to the answering bot's MEMORY or identity in SOUL.
- Automatically capture useful facts from channel turns: rejected because
  it persists unrequested or injected content.
- Treat USER-profile use as the gate for bot MEMORY/SOUL writes: rejected
  because USER, MEMORY, and SOUL have distinct purposes and opt-outs.

## Consequences

A permitted channel turn can make durable changes that affect later replies.
The user must explicitly ask; app tools and configured document/approval
rules apply. Turning USER off remains meaningful and does not disable the
answering bot's own MEMORY or SOUL. Turning MEMORY off blocks MEMORY reads and
writes but does not stand in for the SOUL policy. The model's interpretation
cannot be mechanically proven, so prompt injection remains a risk. No real
Discord, Slack, or AI CLI verification is claimed.

## Open questions

Whether this ADR is accepted. See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
