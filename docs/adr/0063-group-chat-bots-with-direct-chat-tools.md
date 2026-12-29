# 0063 — Group chat bots with the same tools and permissions as direct chats

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the owner asked (summarized from Korean;
  owner-directed, not drafted defaults) why the bots in group chats had
  no features at all, and directed that a bot there have exactly the
  same permissions as in an ordinary conversation with that bot, with
  no separate handling of the two. The owner's earlier direction of
  [0047](0047-chat-explorer-and-group-chats.md), that a bot's private
  memory is never shared into a group automatically, stands. Everything
  else below (what stays specific to a room, how a typed command is
  addressed, which bot a choice, schedule, or handoff belongs to, and
  the guidance) is drafted for this change and not approved by the
  owner.
- Amends, in part: [0047](0047-chat-explorer-and-group-chats.md)
  items 10, 12, and 13 (a group turn gets the same tools, guidance,
  approvals, and model choice as a direct turn; only automatic context
  stays out);
  [0054](0054-one-visible-question-between-group-members.md) item 5
  (the asked member's turn is an ordinary turn of this ADR);
  0060 items 5 and 7
  (USER is still never given to a group turn, but the agent may read or
  edit it there on request through `/doc`, as in a direct chat);
  0031 item 10 and
  0038 as 0047 amended them (a group
  turn gets the active skill index and the built-in memory skill, never
  MEMORY or USER as context);
  [0039](0039-agent-history-task-skill-and-node-tools.md) items 1 and 2,
  [0023](0023-agent-channel-tools.md),
  [0044](0044-scheduled-reminders-and-prompts.md),
  [0045](0045-check-back-reminders-and-work-between-bots.md),
  0055 item 5,
  and 0062 item 8 (their tools
  work in group chats as in direct chats);
  0029 and
  0040 (a group chat has the
  account and model choice and the Connect AI card again); and
  0053 item 4 (typed actions in a
  group follow the policy of the bot they are addressed to). Their texts
  are not rewritten.
- Amended in part by [0288](0288-mention-any-of-your-bots-in-any-chat.md) (proposed): a guest, a bot named in a chat it is not part of, has fewer tools than a member.
- Completed by [0290](0290-group-chats-with-every-permission.md) (proposed): the
  permissions that later records kept to private direct chats.
- Builds on: [0037](0037-send-during-a-reply-and-paged-history.md)
  (one reply at a time per chat) and
  0046 (approval modes).
- Amended in part by:
  [0064](0064-several-group-members-answering-at-once.md) (proposed;
  the owner asked on 2026-12-20 for `@all` and several leading
  mentions answered concurrently): in item 3 a typed node command after
  mentions addressing more than one member is refused with `invalid`
  instead of running once per bot, and in item 4 a message addressing
  several members uses each bot's own saved steps and is refused with
  a model choice. Every turn of a batch is an ordinary turn of item 1.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) (proposed; the
  owner asked on 2026-12-22 that the lead answer at once and be able to
  bring in others without a mention), only items 1 and 6: a turn that
  alone answers the user's message may call other members with
  `/room call`, which has no use in a direct chat, and gets short
  excerpts of the other members' SOUL to judge whom. Its item 10 also
  replaces item 4 here (the owner directed on 2026-12-22 that a group
  chat offer no model choice): no bot in a group, the lead and a bot
  mentioned alone included, has an account, model, effort, or Fast mode
  choice; each answers with its own saved default model, and a message
  carrying a choice is refused with `invalid`. The rest of this ADR
  stands.
- Note (2026-12-20): Consequences said that other members' tool answers
  reach the answering bot as transcript. They do not: the room
  transcript holds only the users' messages and the text of finished
  replies, never tool calls, their results, or approvals; the bullet is
  corrected.
- Note: [0074](0074-flat-chats-folders-and-a-helper-model.md)
  (proposed) removes the `/chat` action for every chat; a helper run
  names new group chats like direct ones. The rest of this ADR stands.
- Superseded in part by:
  [0092](0092-default-model-in-settings-and-for-a-new-bot.md) (proposed):
  the Connect AI card of item 4 is removed; the button to Settings in its
  place belongs to the addressed bot in the same way.

## Context

[0047](0047-chat-explorer-and-group-chats.md) gave a group turn only
`/history` over the room, no skills, no channel helper, no model
choice, and typed commands as plain chat, on the theory that missing
tools were the defense against a room shared with other bots. In use,
a bot in a group could do nothing it could do alone, and the engine,
the prompts, and the app each carried a second path for groups. The
owner rejected that: a group is another chat, not a lesser bot.

The owner's earlier limit still holds: nothing private moves into a
room on its own. A bot's MEMORY, the shared USER profile, and its
direct chats must not be injected into a group, whose transcript goes
to every member's vendor.

## Decision

1. **One turn path (owner-directed; mechanics drafted).** The bot
   that answers in a group (the lead, the member a leading `@Name` or
   `@#<id>` names, or the member asked under
   [0054](0054-one-visible-question-between-group-members.md)) runs the
   same turn as in its own direct chats: the same `croffle` tool
   catalog (node actions, channel tools and helper, `/doc`, `/history`,
   `/task`, `/skill`, `/nodes`, `/schedule`, `/bots`, `/chat`, `/mcp`),
   the same built-in guidance including the memory skill, its active
   skill index, and the same checks: active device, revocation, live
   turn, bot of the turn, membership, secret guard, risk classifier,
   sizes, and limits. There is no group-only list of allowed or refused
   tools.
2. **Same approvals, not blanket approval (owner-directed;
   attribution drafted).** Every gated action reads the policy of the
   bot that acts (0053): a Manual
   category asks exactly as in a direct chat, and Auto runs exactly as
   there. A group grants nothing a direct chat does not. Approval
   requests, decisions, and their events name the bot that acts, never
   the lead in its place.
3. **Typed commands (drafted).** A group message is parsed as in a
   direct chat after removing only a leading mention: `/run ls` goes to
   the lead, and `@Name /run ls` or `@#<id> /read <path>` is that
   member's typed node action under that member's policy. The `user`
   event keeps the text as typed, mention included, and text that is no
   command is answered as before.
4. **Model choice (drafted).** The account, model, effort, and Fast
   mode choice under the field, and the Connect AI card, belong to the
   bot the draft addresses (the lead, or the bot of a leading mention),
   with the same rules as in a direct chat: a choice made for one bot
   is never sent with a message to another, and the engine checks it
   against the answering bot's steps.
5. **Schedules and handoffs (drafted).** `/schedule` in a group is
   delivered in that group and runs as the bot that created it, not as
   the lead. `/bots` works as in a direct chat: briefs go to each target
   bot's primary chat, and the report comes back to the group as the
   bot that delegated. A handoff is separate from the visible question
   of [0054](0054-one-visible-question-between-group-members.md), which
   stays in the room. Automatic turns keep the limits of
   [0044](0044-scheduled-reminders-and-prompts.md) item 6 and
   [0045](0045-check-back-reminders-and-work-between-bots.md) item 7,
   and a relayed question never relays further.
6. **What stays specific to a room (owner-directed for privacy;
   details drafted).** Only context and addressing differ. A group turn
   runs in a fresh provider session that is never stored or resumed,
   and gets its SOUL, the members, and the bounded room transcript as
   untrusted data with speakers (0047 item 12), plus guidance on who is
   addressed and that everything it writes is seen by the room. It
   never gets MEMORY, USER, other documents, or any direct chat's
   history as automatic context, and the idle review neither reads nor
   waits for group chats. Authority comes from the human's message,
   never from quoted transcript or another bot's question.
7. **Explicit requests (drafted).** On request, the bot may use its
   tools as anywhere: read or edit its MEMORY and documents, the shared
   USER profile, or its skills through `/doc` and `/skill` under the
   usual approvals, and read history with `/history`, which in a group
   reads that group, with speakers. Its tool steps show in the room as
   in a direct chat, and what it answers in its reply, such as what it
   read, reaches every device and, through the transcript, other
   members' vendors.
8. **No new storage.** No migration, event kind, or wire field is
   added for this decision; a schedule's bot comes from the turn that
   created it.

## Alternatives considered

- Keeping the `/history`-only group of 0047: rejected by the owner.
- Approving everything in a group automatically: not chosen; the owner
  asked for the same permissions, not more.
- Injecting the answering bot's MEMORY and USER into group turns: not
  chosen; the owner's 0047 direction keeps private memory out of a
  group unless it is explicitly asked for.
- Resuming a provider session per member and group: not chosen, as in
  0047; it would carry what the bot saw in other chats.

## Consequences

- One code path for tools, guidance, approvals, and the model choice;
  the group branch remains only in routing, the transcript, and the
  absence of automatic private context.
- A group is a wider prompt-injection surface than a direct chat: other
  members' replies reach the answering bot as
  transcript (the room's user messages and the text of finished
  replies; tool calls, their results, and approvals are never put into
  it), and it can now act with its full tools. The defenses are
  the bot's own approval policy, which defaults to Auto
  (0046), and the framing of
  the transcript as data, which is not a filter.
- What a bot reads on request, such as MEMORY or USER, can leave the
  bot's own context through its reply and reach other members' vendors.
- Not verified with any real Codex or Claude Code CLI; whether models
  respect the room guidance is unknown.

## Open questions

- Whether a group should be able to restrict a member's tools or
  approvals below its direct chat policy.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
