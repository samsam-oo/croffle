# 0067 — Natural replies and quiet memory steps

- Status: proposed
- Date: 2026-12-20
- Deciders: project owner
- Note: on 2026-12-20 the owner reported (summarized from Korean) that
  when a bot remembers something it keeps talking as if it were using a
  croffle feature, which hurts the user's experience. In the attached
  chat, "넌 지금부터 다날이야" was answered with a promise to save the
  name with croffle's memory feature, then the steps "Read SOUL and
  memory" and "Edited document", then a second reply saying it had
  remembered; "내 이름은 …야" went the same way with croffle's
  profile. The owner asked how Hermes and OpenMausBot handle this
  (methodology reference only, as in
  [0001](0001-product-scope-and-architecture.md)) and, after a
  comparison, directed that it be applied. Owner-directed, not drafted:
  - an introduction, or a new name or character for the bot, is
    answered naturally and remembered quietly;
  - an explicit request to remember gets one short confirmation after
    it succeeded;
  - what the bot remembers is used naturally, without saying where it
    came from;
  - quick internal actions are not announced; longer work gets progress
    in the user's terms;
  - a failed save is said honestly, and how it works may be explained
    when the user asks;
  - routine memory actions are quiet in the chat instead of shown as
    tool steps.
  Everything else below (the guidance text and its examples, which
  calls count as memory actions, the `/memory` labels, and which steps
  the app hides and when) is drafted for this change and not approved
  by the owner.
- Amends, in part:
  [0038](0038-built-in-memory-skill.md) item 3 (the built-in text opens
  with conversation guidance, and a save is confirmed only for an
  explicit request);
  [0031](0031-bot-documents-memory-and-search.md) item 12 (the
  `ai_tool` text of an agent call on the bot's own SOUL or MEMORY or the
  shared USER); and
  [0048](0048-replies-split-at-tool-calls-and-compact-tool-steps.md)
  items 3 and 5 (those steps and `/doc context` are not shown while they
  run or after they succeed, and do not split the reply). Their texts
  are not rewritten.
- Amended in part by:
  [0085](0085-lead-answers-and-may-bring-in-others.md) (proposed), only
  item 6: a `/room call` in a group chat, with which a bot brings in
  other members, is one more step shown only when it failed or its turn
  ended before a result.
- Amended in part by:
  [0090](0090-capture-consolidation-and-skill-learning.md) (proposed),
  only item 5: `/thread`, the notes of one chat, is logged as
  `/memory read` or `/memory edit` too, and so is as quiet in the app.
- Superseded in part by:
  [0096](0096-tool-calls-always-counted-and-listed.md) (proposed; the
  user asked on 2026-12-22 to see memory being read and changed among the
  tool calls), only item 6 for `/memory read`, `/memory edit`,
  `/memory link`, and `/doc context`: these steps, `/thread` included,
  now show, count, and split the reply like any other tool step, without
  what was read or saved. The guidance on how a bot speaks (items 1 to
  4), the labels of item 5, and the quiet `/room call` of 0085 stand. The
  text below is not rewritten.
- Superseded in part by:
  [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md) (proposed),
  only item 5: a `/memory` label may say which kind of memory it was
  (`soul`, `user`, `memory`, or `thread`), `/doc context` is logged with
  the fixed scope `context`, and a success of these calls writes a
  `result` `ok`. IDs, titles, and content stay out of the log.
- Builds on: [0060](0060-one-user-profile-shared-by-every-bot.md)
  (where each fact belongs),
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (the same
  tools in group chats, never private context given automatically),
  [0046](0046-automatic-approval-by-default.md) and
  [0053](0053-approval-settings-per-bot.md) (approvals), and
  [0065](0065-steering-a-running-reply.md) (steering).

## Context

The built-in skill of [0038](0038-built-in-memory-skill.md) explained
where and how to save, but nothing about how to talk about it, and it
said to report a save only after the tool succeeded, which models read
as "always report saves". Replies therefore announced routine memory
work, named product parts ("크로플 기억 기능", "프로필"), and then
confirmed the save a second time after the tool steps. The chat added
two steps per save of the kind 0048 item 5 shows for every tool call.

The log could not tell a routine memory step from other document work:
every agent document call was `ai_tool` `/doc <op>`, and events carry no
document IDs, roles, or contents
([0031](0031-bot-documents-memory-and-search.md) item 12). The app
cannot guess which `/doc edit` touched memory.

Forces: approvals, failures, stops, and interruptions must stay
visible; stored replies are not rewritten; a filter over reply text
would change what the model said and could drop real information;
group chats keep the same tools as direct chats while private context
is never given to them automatically
([0063](0063-group-chat-bots-with-direct-chat-tools.md)); the wire
schema, HTTP routes, tool syntax, and permissions should not change.

## Decision

1. **Conversation guidance first (owner-directed principles; wording
   drafted).** The built-in text (`engine/src/ai/memory.md`) opens with
   guidance on talking with the user that comes before its tool
   procedures and holds for every bot, both providers, and direct and
   group chats alike. Replies keep product, tool, command, document,
   and storage names out and do not narrate routine steps such as
   reading or saving memory, unless the user asks how something works
   or needs it to make a choice. Quick actions get no preamble; longer
   work may get an occasional short update on what the user will get or
   what was found, never a log of steps. What the bot knows is used as
   a person who remembers would use it. Approvals to give or that were
   denied, failures, anything left undone, uncertainty, and the facts
   and results asked for are always said. The bot's voice from SOUL and
   the user's language stand. The guidance changes only wording, never
   what is saved, where, who may see it, or what needs approval.
2. **Introductions and identity (owner-directed; mechanics drafted).** A
   clear, lasting introduction in the user's own message (their name,
   how to address them), or a lasting name or identity given to the bot,
   is saved in the same turn where
   [0060](0060-one-user-profile-shared-by-every-bot.md) item 1 puts it,
   before the reply is written, and then answered once, naturally,
   without a word about saving. A SOUL change still follows the bot's
   "SOUL changes" approval. When the change failed or was denied, the
   reply still answers the person and says plainly what will not be
   kept.
3. **Remember and forget requests (owner-directed; wording drafted).**
   After an explicit request to remember or forget has succeeded, the
   bot acknowledges it once, briefly, in the user's terms, without
   repeating what it saved or saying where. If it was already so, it
   says just that. If it failed, was denied, or the outcome is unclear,
   it says what was not kept or not removed and never claims success.
   This replaces reporting every save as a general rule.
4. **Only the guidance changes speech (drafted).** Neither the engine
   nor the app filters, rewrites, or suppresses reply text. Stored
   `assistant_part` and `assistant` events and earlier messages stay as
   they are. Following the guidance is up to the model.
5. **Memory labels in the log (drafted).** The agent still sends `/doc`;
   there is no new tool, operation, syntax, approval category, or route.
   A `/doc` `read`, `edit`, or `link` whose `id` is the turn's bot's own
   SOUL or MEMORY (by that bot's `bot_contexts` row) or the one USER
   document is logged as `ai_tool` `/memory read`, `/memory edit`, or
   `/memory link`. The label names no role, ID, or content. The role is
   never taken from a title, metadata, or another bot's document; such
   calls, `context` (still `/doc context`), `history`, `search`,
   `create`, and every call on other documents keep `/doc <op>`. A SOUL
   `edit` or `link` that waits for a manual approval logs its approval
   exactly as before, with the exact `/doc` action as its text and
   `document <id> version <v>` as its result. Failures still append an
   `error` with the fault code, every write still appends
   `document_changed`, and `ai_boundary` is unchanged. Group turns label
   the same way; what they may reach is that of 0063.
6. **Quiet steps in the app (owner-directed: quiet memory actions; rules
   drafted).** The app does not show a tool step whose `ai_tool` text is
   exactly `/memory read`, `/memory edit`, `/memory link`, or
   `/doc context` while it runs or after it succeeded, live and when
   history is replayed or paged. The reply text around such steps reads
   as one message: only a visible step splits it at its `ai_boundary`.
   Such a step shows, as a tool step of 0048 item 5 that splits the
   reply like any other, when its call failed ("Couldn't …", in plain
   words without storage names) or when its turn was stopped, failed, or
   interrupted before its result. Approvals are never hidden. Every
   other step shows as before: ordinary document actions, `/doc edit`
   in logs written before this change (it may have been a memory edit,
   but the app does not guess), `/doc search` and `history`, and every
   other tool. Reply text and its streaming, Stop and the running state,
   and each bot's name and avatar in group chats are unchanged.
7. **What stays.** Storage, where a fact belongs (0060), what group
   chats get as context, the idle review, steering (0065), approvals
   and their settings, permissions, HTTP routes, the wire schema, and
   the `/doc` grammar are unchanged. No migration.

## Alternatives considered

- Filtering or rewriting replies (for example removing "저장할게요"):
  not chosen; it changes what the model said, depends on language, and
  could drop a real failure or approval.
- Hiding every `/doc` step: not chosen; ordinary document work is real
  work the user may want to see, and old `/doc edit` steps cannot be
  told apart.
- A separate `/memory` tool for the agent: not chosen; it would
  duplicate the `/doc` rules, approvals, and grammar for a difference
  that only the display needs.
- Putting the role or document ID in the event: not chosen; events
  carry no IDs or contents (0031 item 12), and the label is enough to
  decide what to show.
- A quiet status line instead of no step, which the owner offered as an
  option: not chosen (drafted) to keep the chat plain; see Open
  questions.
- Guidance only in SOUL: not chosen; SOUL is per bot and editable, and
  the principles hold for every bot.

## Consequences

- Routine memory work no longer shows in the chat; the user learns of a
  save from the reply's words or by asking. An edit of MEMORY or the
  shared USER made after misleading text leaves no visible step when it
  succeeds; `document_changed` events and the stored versions remain the
  way to find and revert it ([docs/security.md](../security.md#bot-documents)).
- An event now tells that a call concerned the bot's own SOUL or MEMORY
  or USER, not which one, and never its content.
- Older engines log `/doc <op>`, so their steps stay visible; an app
  from before this change shows `/memory …` steps with its generic
  labels.
- Existing messages, including earlier replies that announced saves,
  stay as they were.
- The changed chat screens need the first-view review of
  [0032](0032-at-a-glance-ui-and-first-view-review.md).
- Not verified with a real Codex or Claude Code CLI; how reliably models
  follow the guidance, in Korean and English, is unknown.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether a quiet hint (for example a small "remembered" mark) should
  show instead of nothing.
- Whether `/doc history` of these documents should also be quiet.
- Whether an agent change to USER should ever be shown or approved
  (see 0060's open questions).
