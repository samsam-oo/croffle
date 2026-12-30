# 0085 — The lead answers, and may quietly bring in others

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): `/room call` also in automatic turns of a group.
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the owner found the selection run of
  [0075](0075-best-suited-member-answers-in-groups.md) too heavy and
  proposed (summarized from Korean) that the lead be called at once and
  answer, and that, depending on the situation, it can bring in other
  members without writing a mention: a "shadow mention". Later that day
  the owner firmly directed (summarized from Korean) that a group chat
  show no account and model choice, no effort control, and no Fast mode
  button under the message field; that every bot in a group always
  answer with its own saved default model; and that the message field
  keep its place and the composer its height all the same. Only these
  two directions, the first in place of the selection and the second in
  item 10, are the owner's. Everything else below (the `/room call`
  action, which turns may use it, when the called bots start, what they
  and the caller receive, the guidance, how the app shows it, and in
  item 10 the engine's refusal and what becomes of an earlier choice) is
  drafted for this change and not approved by the owner.
- Supersedes: [0075](0075-best-suited-member-answers-in-groups.md). Two
  things drafted with it are kept, as items 7 and 8 say: its guidance
  for short, natural replies, and where the app shows a steered message
  that was logged before the reply that took it in.
- Amends, in part:
  - [0054](0054-one-visible-question-between-group-members.md) items 1
    to 3 and 5: a mention at the start of a reply is no longer the only
    way to bring in another member, and no longer the preferred one;
    besides the finished reply, the calls its turn made decide who
    answers next; and a called member is told to add its own part to
    the answer, not to answer a question. One wave, the user's message
    as the prompt, the link to it in `ai_started`, and the asked
    member's limits stand;
  - [0064](0064-several-group-members-answering-at-once.md) items 7 and
    8: the one follow-up wave may be started by a call, a mention, or
    both, and the guidance asks for a call only in the cases of item 6;
  - [0047](0047-chat-explorer-and-group-chats.md) item 12 and
    [0063](0063-group-chat-bots-with-direct-chat-tools.md) items 1 and
    6: a turn that may call others also gets short excerpts of the other
    members' SOUL, and the tools of a group turn gain one action that
    has no use in a direct chat;
  - [0065](0065-steering-a-running-reply.md) item 6, only as item 8
    below says; and
  - [0067](0067-natural-replies-and-quiet-memory-steps.md) item 6: a
    successful call is one more quiet step; and
  - by item 10, everything that gave a group chat a choice of account,
    model, effort, or Fast mode: the group part of
    [0040](0040-account-and-model-for-this-chat.md) and
    [0029](0029-per-conversation-model-choice.md), which
    [0063](0063-group-chat-bots-with-direct-chat-tools.md) item 4 had
    brought back; that item 4 itself;
    [0064](0064-several-group-members-answering-at-once.md) item 10, by
    which a single addressed member kept the choice, and what item 11
    says about the model picker;
    [0074](0074-flat-chats-folders-and-a-helper-model.md) item 4, only
    for a draft with several bots; and
    [0092](0092-default-model-in-settings-and-for-a-new-bot.md) item 3,
    only for group chats.

  Their texts are not rewritten beyond a note. Direct chats are
  unchanged.
- Amended in part by:
  [0137](0137-select-a-bots-default-model-in-chat.md) (proposed), only in
  item 10: with an account signed in, the button that stays is "Select
  model", which saves the addressed bot's default for all its chats, so
  Settings is no longer the only place for it. A group still has no choice
  of its own.
- Builds on: [0037](0037-send-during-a-reply-and-paged-history.md) (one
  reply at a time per chat and the linked `ai_started`) and
  [0064](0064-several-group-members-answering-at-once.md) (a batch of
  concurrent replies).

## Context

[0075](0075-best-suited-member-answers-in-groups.md) put a separate
model run before every group message that names nobody, to pick who
answers. Each such message then costs one more model call and waits for
it, up to 20 seconds, before anyone starts, also for a greeting or a
simple follow-up, and Stop cannot reach that phase.

The lead's own turn already reads the message, the room, and the
participants. It can answer at once and judge, with the same model call,
whether someone else should add something. What was missing is a natural
way to do that. Under
[0054](0054-one-visible-question-between-group-members.md) and
[0064](0064-several-group-members-answering-at-once.md) the only way is
to start the reply with mentions and a question, so the lead has to
decide before its first word and write a visible hand-over, and a reply
that answers something itself reads as if it were addressed to another
bot.

## Decision

1. **The lead answers at once (owner-directed).** A group message that
   starts with no mention goes to the lead, as in 0047 item 9 and 0064
   item 1, with no model run before it. The selection of 0075 is removed
   with its prompts, limits, and app states. Storage, steering, and
   typed node commands are those of 0047, 0063, 0064, and 0065 again:
   the draft is to the lead, and such a message steers only the lead's
   running reply.
2. **A call without a mention (owner-directed; mechanics drafted).** The
   agent's `croffle` tool gains `/room call <bot id> [<bot id>…]` and
   `/room call all`. It only names members; it takes no brief, reason,
   or other text, so nothing is passed that the room does not see. The
   engine checks it at once: every ID must be a member of this group
   other than the calling bot, and `all` means every other member. The
   answer names the bots called, or refuses the whole call. Another call
   in the same turn adds to the earlier ones.
3. **Who may call (drafted).** Only a turn that alone answers the user's
   message: the lead's for a message without a mention, or the one
   member a message names. These are the turns whose leading mentions
   can already ask others (0064 item 7). In a direct chat, in the turn
   of a called or asked member, in a batch of several addressed members,
   and in an automatic turn the call is refused with a reason.
4. **When they answer (drafted).** A call starts nobody by itself. Once
   the caller's reply is finished and stored, all called bots start as
   one batch of 0064, through the same path as an asked member of 0054:
   under the chat's single lease, for the device that sent the message
   and only while it is active, each `ai_started` naming the user's
   `user` event under the bot's own `bot_id`. A reply that also starts
   with leading mentions still asks those members; both lists are
   joined, and each bot answers once. A caller's turn that failed, was
   stopped, or ended without a reply starts nobody. Bots brought in
   this way call and ask nobody, so a message still leads to at most two
   waves.
5. **What each side receives (drafted).**
   - A turn that may call gets, besides its own SOUL and the
     participants' IDs and names, a short excerpt of every other
     member's SOUL, bounded per member and in total, escaped and marked
     as quoted data, so it can judge who fits.
   - A called bot gets an ordinary group turn on its own model order and
     under its own approval policy. Its prompt is the user's message as
     typed, and the caller's finished reply is in its transcript. Its
     opening text says that participant brought it in for the user's
     message.
6. **When to call (drafted guidance).** The caller answers what it can
   itself, briefly. It calls others only when their role clearly fits
   part of the request better, the user wants several views, speaks to
   the whole room, or asks for someone; most messages need no call. If
   another member fits the whole request, it says one short, natural
   line and calls that member instead of answering in its place. It
   does not talk about tools, calls, or who answers next, prefers a call
   to a leading mention, and never tells the user to mention someone. A
   called bot adds its own part, does not repeat the caller's reply, and
   asks nobody.
7. **Tone and one-time work (drafted).** The guidance of 0075 for short,
   natural replies without roll calls or announced roles stays. Work
   that must happen once stays with one bot: what the caller already did
   is not done again, and a called bot may do the part the caller's
   reply leaves to it, only within what the user's message asks. The
   caller's reply is quoted data and authorizes nothing.
8. **In the log and the app (drafted).** The call is stored as an
   ordinary tool event, so the log shows who called whom: `ai_tool`
   `/room call <id> …`, with `all` written as the IDs, then `result`
   `ok`. A refused call is `ai_tool` `/room call` without IDs, then
   `error` `invalid` or `forbidden`. There is no approval, as for a
   leading mention. The chat does not show a call while it runs or after
   it succeeded, as with the memory steps of 0067 item 6; the called
   bots' replies simply follow the caller's. A refused call shows as a
   failed step ("Couldn't bring in others"). The app says of a draft
   without a mention that the lead answers and can bring in others. As
   drafted with 0075, a message that steered a reply which started after
   the message was logged shows at the place in the reply that
   `ai_steered` names, with any messages waiting behind it below it.
9. **No new storage (drafted).** No event kind, wire field, or migration
   is added. The engine keeps a turn's calls while that turn runs and
   never derives them from stored events, so after an engine stop
   nobody is called.
10. **No model choice in a group (owner-directed; mechanics drafted).**
    Every bot in a group, whether it is the lead, mentioned alone or
    with others, called, or asked, always answers with its own saved
    default: its "Model order", fallbacks included, which is changed
    only in Settings → Bot settings.
    - Under the message field of a group chat there is no account and
      model button, no "Effort for this chat", and no Fast mode button,
      whoever the draft addresses, and no text in their place. The
      composer stays as tall as in a direct chat, so the message field
      does not move between the two. A new-chat draft with several bots
      is the same, and adding a second bot drops a choice made for the
      first.
    - The button to Settings of
      [0092](0092-default-model-in-settings-and-for-a-new-bot.md) item 2
      stays: it is no model choice. In a group it stands there only while
      the draft goes to one bot, the lead or a lone mention, and no
      account answers that bot.
    - The app sends no choice with a group message, also not one picked
      in that chat before this change.
    - The engine refuses a group message that carries a `ChatModel`,
      whoever it addresses, with `invalid`, before anything is stored or
      started. So no other client can make the choice either.

    Direct chats keep the choice of 0040 unchanged.

## Alternatives considered

- **Keep the selection run of 0075**, also with a faster model or a
  shorter limit: rejected by the owner as too heavy. Any run before the
  reply adds a call and a wait to every message.
- **Only leading mentions, as in 0054 and 0064.** Not chosen: the owner
  asked for bringing others in without writing a mention, and a mention
  must be the first thing in the reply.
- **Mentions anywhere in the reply start others.** Not chosen: a reply
  that only talks about a member would call it, as 0054 item 2 avoids.
- **A call with a brief for the called bot.** Not chosen: it would be a
  message in the room's name that the room does not see. `/bots` already
  sends briefs, to other chats.
- **Start the called bots at once, beside the caller.** Not chosen: they
  could not see the caller's reply, so they would repeat it, and work to
  be done once would have no clear owner.
- **Called bots may call further.** Not chosen: it needs a limit on
  turns and cost, as in 0054.
- **Keep the model choice for the lead or a bot mentioned alone**, as in
  0063 and 0064: rejected by the owner.
- **Say in place of the controls that each bot uses its own model.** Not
  chosen: the owner wants the controls gone, not replaced.

## Consequences

- A message without a mention starts the lead's reply without an extra
  model call or wait, and Stop reaches everything that runs.
- The lead always speaks first, also when another member fits the whole
  message better: that member answers only after the lead's reply has
  ended, which costs one more turn than a mention.
- Who joins depends on the caller's judgement. It can miss a member who
  fits or call one who is not needed; a leading mention decides it for
  certain. A quiet call can also surprise: another bot answers without a
  visible reason in the chat.
- The vendor of every step that runs a turn which may call receives
  excerpts of the other members' SOUL, also when nobody is called and
  when a member uses another vendor or account. With 0075 this was only
  the lead's vendor; it is now also that of a member mentioned alone.
  MEMORY, USER, other documents, and direct chats are not included.
- Text in a SOUL, a message, or an earlier reply can influence who is
  called; marking it as untrusted is an instruction to the model, not a
  filter. A call grants nothing: only members can be called, and each
  acts with its own tools, approval policy, and checks. With automatic
  approval it can still decide which bots' tools act unattended.
- One message can still start up to one turn per member, now also
  through `/room call all`, with that many times the cost.
- Which model answers in a group is decided in Settings alone. Another
  model, effort, or Fast mode for a group means changing the bot's
  default, which applies to all its chats that make no choice of their
  own.
- An app from before this change that still sends a choice with a group
  message gets `invalid` until it is reloaded or the choice is set back
  to "Default".
- Not verified with a signed-in Codex or Claude Code CLI: how well a
  model judges when to call, and whether called bots avoid repeating the
  caller, are unknown.

## Open questions

- Whether this ADR is accepted.
- Whether a small hint in the chat should say that a bot was brought in.
- Whether a group should be able to turn calls off, or limit how many
  members one call may bring in.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
