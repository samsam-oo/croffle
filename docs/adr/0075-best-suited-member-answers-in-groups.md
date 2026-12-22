# 0075 — The best-suited group member answers a message without a mention

- Status: superseded by [0085](0085-lead-answers-and-may-bring-in-others.md)
- Date: 2026-12-22
- Deciders: project owner
- Note (2026-12-22, last): the owner found the separate selection run
  too heavy; the lead answers at once again and may bring in others
  without a mention, per the proposed
  [0085](0085-lead-answers-and-may-bring-in-others.md). The selection
  described here is removed, and the amendments below no longer hold,
  except that 0085 keeps the guidance for short, natural replies
  (item 9) and where the app shows a message that steered a reply
  started after it (end of item 7). The text below is history.
- Note: on 2026-12-22 the owner asked (summarized from Korean) that a
  group chat work like Grok Bot's, where a message that names nobody is
  answered by whichever bot suits it instead of always by the lead, and
  that the group prompts be refined to match; the owner added that
  Hermes has this too. Only that direction is decided. Everything else
  below (a separate selection run, who runs it, its limit, input,
  output, and policy, the fallback, steering, and the app) is drafted
  for this change and not approved by the owner.
- Amends, in part:
  [0047](0047-chat-explorer-and-group-chats.md) items 9 and 10 (the
  lead no longer answers by default, and the app no longer says so);
  [0064](0064-several-group-members-answering-at-once.md) items 1 and 8
  (its default of the lead for a message without a mention);
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) item 4 (a
  draft without a mention has no model choice); and
  [0065](0065-steering-a-running-reply.md) items 1 and 6 (which running
  reply a group message without a mention may steer, and where the app
  shows one sent before that reply started). Their texts are not
  rewritten beyond a note. Direct chats are unchanged.
- Builds on: [0037](0037-send-during-a-reply-and-paged-history.md) (a
  stored message answered by a later `ai_started` that names it),
  [0054](0054-one-visible-question-between-group-members.md) (a bot
  asking other members in the room), and
  [0063](0063-group-chat-bots-with-direct-chat-tools.md) (group turns
  with direct chat tools).
- Note (2026-12-22, later): the user asked that only the account and
  model choice stand under the message field, in existing and new chats.
  For a draft without a mention the choice of item 10 is therefore
  hidden without a text in its place, and no line there says that the
  best-suited participant answers. Item 10 otherwise stands.

## Context

Since [0047](0047-chat-explorer-and-group-chats.md) the lead has
answered every group message that starts with no mention. When
[0064](0064-several-group-members-answering-at-once.md) added `@all` and
several mentions, the owner was unsure what a message without one should
do, and the draft kept the lead and asked it to bring others in. A
question for another member therefore still went through the lead first,
and a room with specialists felt like a chat with the lead.

Two products the owner named do this differently:

- **Grok Bot.** Its
  [documentation](https://docs.grok.com/grok-bot/chat-and-collaboration)
  (read on 2026-12-22) tells users to write normally in a group to let
  the participating bots decide who should respond, and to use `@` when
  one of them owns the request. It does not say how that is decided.
- **Hermes.** Nothing in this repository says which Hermes is meant; it
  was taken to be
  [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent)
  (MIT). In its gateway-owned rooms a user can choose automatic
  selection: a short model call without tools picks the members a
  message is for
  ([`hosted_room_router.py`](https://github.com/NousResearch/hermes-agent/blob/main/gateway/hosted_room_router.py)).
  That is one option of a room; its default gives everyone a turn, in
  which a bot may pass. Only the idea is used here. No Hermes code or
  prompt text is copied.

## Decision

All items are drafted; the owner directed only that the best-suited
member answers.

1. **Which messages.** The engine selects who answers a plain chat
   message in a group chat that does not start, after any whitespace,
   with `@` and carries no account or model choice. A typed node command
   (`/run`, `/read`, `/write`, `/computer`) without a mention, and a
   message without a mention that carries such a choice (an API client;
   the app sends none), are still answered by the lead without a
   selection. Direct chats, messages with leading mentions, automatic
   turns, and questions between bots work as before.
2. **Order.** The message is stored first, as its `user` event, so every
   device shows it at once. Its `bot_id` is the lead's and only a
   placeholder: it does not say who answers. Then the selection runs,
   holding the chat's lease. Then each chosen bot gets one `ai_started`
   under its own `bot_id`, whose text is the decimal cursor of the
   `user` event, as for a queued message, here also when nothing was
   waiting. There is no new event kind, wire field, or migration. A
   queued message is selected for only when it is first in line, so the
   selection sees the replies before it.
3. **The selection run.** One one-shot run without tools or a stored
   session, on the lead's own ordered AI steps, with 20 seconds in total
   whatever steps it tries. It gets each member's ID, name, and a
   bounded excerpt of its SOUL, a bounded number of recent messages of
   this chat with their speakers, and the new message, all quoted as
   untrusted data. It must answer with only `{"bots":[<id>,...]}`, best
   suited first. Its text is never shown or stored as a reply.
4. **Who is picked.** The prompt, written for croffle, asks for:
   - usually exactly one bot;
   - for a follow-up or a correction, the bot the user was just talking
     to, unless the topic clearly belongs to another;
   - a bot named anywhere in the text before others;
   - several only when the request really has separate parts for them,
     or, like everyone, when the user speaks to a group of them or the
     whole room, such as a greeting to all or a request for the opinion
     of two of them;
   - the lead when it is unclear.
5. **Always an answer.** Any failure, the time limit, malformed output,
   an unknown ID, or an empty list makes the lead answer. At least one
   bot always answers; no bot can pass and there is no silent outcome.
6. **Several chosen bots** answer concurrently as one batch of
   [0064](0064-several-group-members-answering-at-once.md), each on its
   own saved model order, and no reply of that batch asks anyone
   further. One chosen bot answers alone and may ask other members once
   ([0054](0054-one-visible-question-between-group-members.md)), so what
   0064 item 8 asked of the lead now holds for whichever bot was chosen.
7. **During a reply.** A plain message without a mention and without an
   account or model choice may steer the running turn of the message
   right before it when that message went to exactly one bot, chosen or
   mentioned, whichever it is; no selection runs for it then. Every
   other condition of [0065](0065-steering-a-running-reply.md) item 1
   stays. After a message that went to several bots it queues, also
   while only one of them still answers. One sent during the selection
   waits for its outcome: if one bot was chosen, it may then steer that
   bot's turn on the same terms. Its `user` event then comes before that
   turn's `ai_started`; the app shows it above the reply at first and,
   once the turn takes it in, at the place in the reply that
   `ai_steered` names, with any messages waiting behind it below it.
8. **Stop.** Stop needs a running turn, and during the selection there
   is none yet, so it cannot stop the selection; the 20 seconds bound
   it. Stop works as before once a chosen bot has started.
9. **Turn guidance.** A bot chosen this way is told that the user named
   nobody and that croffle picked it, and with whom, because it fits.
   It answers directly, without commenting on being picked, and the
   group guidance asks for short, natural replies without roll calls or
   announced roles.
10. **In the app.** A group draft without a mention no longer names the
    lead as its addressee, a sent one does not claim to be to the lead,
    and the model choice is replaced as for several addressees, so no
    override is sent. The hint says that the best-suited participant
    answers. The lead stays a fixed role of the group: it runs the
    selection, answers when no one fits better or the selection fails,
    takes commands without a mention, and comes first in `@all`.

## Alternatives considered

- **Every bot decides for itself whether to answer.** This is how Grok
  Bot's documentation words it, and what Hermes does by default with
  passes. Not chosen: bots deciding separately can all answer the same
  thing or all stay silent, and each message costs one model call per
  member, up to 64.
- **The lead's own turn answers or hands over.** This was the draft of
  0064. Not chosen: the lead speaks first even when the message is not
  for it, and every handover costs a whole visible reply.
- **Everyone answers when the selection fails**, as Hermes does. Not
  chosen: one failed call would then start up to 64 replies, with their
  cost and, under automatic approval, their node actions. One answer
  from a known bot is the smaller mistake.
- **Rules or keywords without a model.** Not chosen: they cannot tell
  which SOUL fits a free-form request, or what a follow-up belongs to.
  Not evaluated in depth.
- **A separate model setting for the selection**, as Hermes allows. Not
  chosen now; the lead's steps already exist and need no setup.
- **The engine-wide helper model** of
  [0074](0074-flat-chats-folders-and-a-helper-model.md), drafted at the
  same time for titles and organizing. Not evaluated in depth: it could
  be faster, but it belongs to no bot and would send SOUL excerpts and
  room messages to an account that may belong to no member of the group.
- **A new event for the selection phase**, with its own Stop. Not
  chosen: it adds wire and app state for a phase of at most 20 seconds.
- **Keep the lead as the default.** Rejected by the owner's request.

## Consequences

- Every message the engine selects for costs one extra model call on the
  lead's account and waits for it, up to 20 seconds, before any reply
  starts. A leading mention avoids both.
- The vendor of each of the lead's steps the selection tries receives
  excerpts of every member's SOUL and recent messages of the room, also
  when the lead does not answer and when a member uses another vendor or
  account. Before, a member's SOUL went only to the vendors of its own
  steps. MEMORY, USER, other documents, and direct chats are not part
  of the input.
- Text in a SOUL, in a message, or in an earlier reply can influence
  which bots are chosen; marking it as untrusted is an instruction to
  the model, not a filter. The choice grants nothing: only members of
  the group can be chosen, and each runs with its own tools, approval
  policy, and checks. With automatic approval, though, a manipulated
  choice can still decide which bot's tools act unattended.
- Stop does nothing during the selection (item 8).
- A message whose engine stops during the selection keeps its `user`
  event without an answer, like a queued message of 0037; it is not
  resumed.
- A group whose lead has no usable AI gets no selection: the lead is the
  fallback, and its turn fails as `unauthorized`. A leading mention
  still reaches the other members.
- A message without a mention sent during a single reply can reach that
  bot although another would suit it better; a mention avoids it.
- The `bot_id` of such a `user` event is not the answering bot; clients
  must read that from `ai_started` and the reply.
- Not verified with a signed-in Codex or Claude Code CLI: how well a
  model picks, how often 20 seconds are not enough, and how much the
  selection costs are unknown.

## Open questions

- Whether the selection should have its own, faster model setting, or
  use the helper model of 0074.
- Whether a group should be able to go back to the lead always
  answering.
- Whether Stop should reach the selection.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
