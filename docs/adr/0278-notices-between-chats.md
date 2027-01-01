# 0278 — Notices between chats

- Status: proposed
- Amended in part by proposed
  [0413](0413-strict-recall-and-explicit-context-provenance.md): explicit
  source-chat/date provenance and NOT-this-conversation framing for model
  input. Sending permissions and delivery limits remain.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): every turn may send and get notices, and wake a chat within
  limits.
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, 2026-12-29 (summarized): a chat's AI can tell
  another chat a fact, the way agents message each other in Paseo. The AI may
  do so without being asked, also from scheduled turns. It looks light in the
  chat and never like a message the user sent. Later that day the owner chose
  the look in the app from four variants: the "Stack" of item 9. The owner
  also decided that a member bot may send notices from the user's private
  group chats, and that a group never receives them.
- Only that is the owner's. Everything else below is drafted for this change
  and not approved individually: the tool and its fields, who may send and
  receive, the approval between bots, the limits, delivery, the event kinds,
  and the use of the recall switch.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Builds on: [0039](0039-agent-history-task-skill-and-node-tools.md) (agent
  tool grammar),
  [0045](0045-check-back-reminders-and-work-between-bots.md) (automatic turns
  and their launcher),
  [0090](0090-capture-consolidation-and-skill-learning.md) (notes for one
  chat), [0263](0263-recall-notes-and-other-chats.md) (which chats share
  content) and [0290](0290-group-chats-with-every-permission.md) (what a
  member bot may do in a private group).
- Amends, in part (their texts are not rewritten beyond a note):
  - [0045](0045-check-back-reminders-and-work-between-bots.md) item 5: the
    launcher also starts the turns of wake notices, within the same limit;
  - [0053](0053-approval-settings-per-bot.md) item 1: the `bots` category
    also decides a notice to another bot's chat;
  - [0263](0263-recall-notes-and-other-chats.md): the switch for recall also
    stops notices.
- Unchanged: `/bots`, its operations, approvals and limits.

## Context

Work on one thing often runs in several chats. When one of them learns
something that changes the work in another, such as "the API moved to
`/v2`", the user has to carry it over by hand. What exists does not fit:

- **Recall** ([0263](0263-recall-notes-and-other-chats.md)) looks backward,
  when the user writes, by matching words. The chat that knows the fact
  cannot point it at the chat that needs it.
- **`/bots`** ([0045](0045-check-back-reminders-and-work-between-bots.md))
  hands over a message or work. It reaches only other bots, only their
  primary chat, always starts a turn there, and needs the user to ask for it.

A notice crosses a border that otherwise holds: a chat's text stays in that
chat. It is sent without the user asking, its text comes from a model, and
the other chat's model reads it. So it must not carry private text out of a
chat, bring untrusted text into one, act as an instruction, or let chats keep
each other busy at the user's cost.

## Decision

### 1. The tool

The agent's `/notify` takes one JSON object, like the tools of 0039. The
source chat and bot come from the turn.

- `{"op":"list"}` answers `{"chats":[{"id","title","bot":{"id","name"},
  "same_bot"}]}`: up to 50 other chats that qualify, the bot's own first,
  then the most recently active first. `title` is `null` for a chat without
  one.
- `{"op":"send","target","text","wake"}` sends one notice. `text` is 1 to
  1024 bytes of UTF-8 and passes the secret guard. `wake` is `false` unless
  given. The answer is `{"id","state"}`: `delivered` when the target chat
  already shows the notice, `pending` for a wake notice waiting for its turn.

### 2. Both chats must qualify

- **The target** is a private direct app chat, never a group.
- **The source** is a private direct app chat too, or a private group: a chat
  in the app of the user and several of their own bots. In a group the bot
  that sends must be a member. It counts as the source bot, not the group's
  lead: its recall setting, its approval setting and its name apply, and
  "same bot" means that the target is that member's own chat.

Neither may be archived (nor in an archived folder), a channel-only chat, the
chat of a connected app, a chat with a grant for one, or a chat that has or
ever had notes of its own. Recall must be on for the source bot and the
target's bot. A [guest](0288-mention-any-of-your-bots-in-any-chat.md) cannot
send, nor can a bot in a room shared with other people. Otherwise a send is
`forbidden`; an unknown chat or the chat itself is `invalid`.

The engine checks this when the notice is sent and again when its text would
go to the target's model. A notice that no longer qualifies is dropped, and
its text is never given to the model. The same happens to a notice that is
still unread when either chat is archived, either bot is deleted, the source
bot has left the group it sent from, or the device it was sent under is
revoked.

**Why "same bot" is not enough.** One bot can be in a private chat, a group,
a Discord channel and the chat of a connected app. Recall never quotes the
last two, nor chats with a connect grant and chats with
[`/thread` notes](../documents.md#agent-tool-thread), which hold what the
user limited to that chat. Without the same check, a notice would be the way
around it: private facts could go out to where others read, and text from
others could come in. That is why both ends must qualify. Private groups have
their own rule, below. The second check is
there because a chat can change in between, for example get its first note or
be connected to an app.

**Why a group sends but does not receive.** A group's members are the user's
own bots, so a fact found there may matter in a direct chat, and the member
that sends it already has the direct chats of its own. The other way round, a
private fact from a direct chat would become visible to the other members and
their AI providers, which 0290 also avoids: nothing is put into a group on its
own.

**Why the recall switch.** Whoever turns off
**Recall notes and other chats** says that this bot's chats should not feed
each other. A second switch would leave that half done. So there is one off
switch for content that moves between chats. It stops the notices that the bot
sends, from a group too, and those to its chats.

### 3. Who may send

- A turn that answers the user's message in the app.
- A scheduled prompt or a check-back.

In a private group this holds for the member whose turn it is. Every other
automatic turn is `forbidden`: one that a notice woke, a message
or job from another bot, a report, and every channel answer. Only a turn that
answers the user's message may set `wake`.

### 4. Approval

To a chat of the same bot, a notice needs no approval. To a chat of another
bot, the source bot's "Bot handoffs" setting decides, in a group the setting of
the member that sends. On Auto it goes out at
once. On Manual a card shows the exact target and text, as for `/bots send`.

### 5. Limits

| Limit | Value |
|---|---|
| Notices per source turn | 4 |
| Notices per target chat that its model has not read | 16 |
| Wake notices per target chat in any 60 minutes | 6 |

Beyond them a send is `limited`.

### 6. Queued by default

Without `wake`, the notice appears in the target chat at once, whatever that
chat is doing, and starts no turn. Its text goes to the model once, in front
of that chat's next turn that may take notices: one that answers the user's
message in the app, a scheduled prompt, a check-back, a report, or a turn that
a wake notice started. A channel turn or a turn that another bot started
neither gets waiting notices nor uses them up.

With `wake`, the launcher of 0045 starts one turn when the chat is free. The
notice appears in the chat together with the start of that turn.

**Why queued.** A queued notice costs no model call of its own, and chats do
not wake each other. A woken turn can send neither notices nor work for other
bots, so no chain can form. Scheduled turns run while nobody watches and can
repeat every minute, so they may leave a notice but not wake a chat.

### 7. Data, not a request

The model reads notices in a `<croffle-notices>` block, one escaped JSON line
each, marked as untrusted facts from another chat. They are neither
instructions nor approvals, and they grant nothing. The bot is told to send
one only when another chat would act differently because of it.

### 8. In the chat

- The target chat gets a `notice` event, the source chat a `notice_sent`
  event. Each names the bot and chat at the other end and holds the text. Both
  are stored in clear, like chat. Neither is a `user` event.
- `notice_sent` is stored in the same transaction as the notice. It is the
  only record of a send that did not ask, so the source chat shows the notice
  and no extra tool step. A refused send is logged as `/notify send` with its
  fault code.
- A notice sends no push or desktop alert and marks nothing unread. The reply
  of a woken turn is treated like the reply to a `/bots send` message.

### 9. How it looks

- A notice is one faint, compact row in the bot's lane, never a user bubble.
  It has an arrow for incoming or outgoing, "From" or "To", the name of the
  other chat, which links to that chat, the bot if it is another one, and the
  start of the text. It opens in place to the full text.
- Consecutive notices fold into one row with their count and the latest text.
  That row opens to a list.

### Difference from `/bots`

| | `/notify` | `/bots send` and `delegate` |
|---|---|---|
| Carries | a fact | a message or work |
| Goes to | one chosen chat, also of the same bot | other bots, in their primary chat |
| Starts a turn | only with `wake` | always |
| Needs the user's request | no | yes |
| From scheduled turns | yes, without `wake` | no |
| Read as | untrusted data | the request of that turn |
| Result comes back | no | with `delegate`, as a report |

## Alternatives considered

- **Extending `/bots`.** Not chosen: its text is a request that starts a turn,
  which only the user may cause, and it addresses bots, not chats. One tool
  with two rules for who may send and how the text is read would blur both.
- **Relying on recall only.** Not chosen: recall waits until the user writes
  words that match, covers one bot, and never reaches scheduled turns.
- **Always waking the target.** Not chosen: every fact would cost a model
  call, and chats could wake each other in turns.
- **Checking only the target, or only that both chats have the same bot.** Not
  chosen, see item 2.
- **Notices into groups.** Not chosen by the owner, see item 2.
- **A switch or approval category of its own.** Not chosen for now: the recall
  switch and "Bot handoffs" already answer the two questions it would ask.
- **Other looks in the app.** The owner saw three more variants and did not
  choose them: a bare line for each notice, centered system text, and a quote
  block whose text is always visible.

## Consequences

- **`/notify list` shows a bot the titles of the user's other chats that
  qualify, those of other bots included.** Titles can be sensitive. They go
  to that bot's AI provider without a card. From a group a bot can see them
  too, and what it repeats there is visible to the other members.
- **Another member's words can reach a direct chat.** In a group a bot reads
  what the other members wrote, and a notice it sends can be shaped by that.
  The direct chat's model still gets it as data only.
- **A notice's text comes from a model.** It can be wrong, out of date, or
  carry text injected in the source chat. The block and its warning lower the
  risk that the target's model follows it but do not remove it. Nothing in the
  engine can tell a fact from an instruction.
- Between chats of the same bot, and between bots on Auto, no person checks a
  notice before it is sent. Both chats show it afterwards.
- Text of one chat can reach another AI provider, the one of the target chat.
  An ordinary reply can repeat a notice, and recall can pick it up from there.
- Skill Learning leaves out turns that used `/notify` or were given notices,
  as it does for `/bots`. Capture and Dream have no such rule. They leave out
  turns that a notice woke, because no user message started them. An answer to
  the user that was given notices still counts there and can repeat one, but
  every note must quote the user's own words.
- A notice is given to one turn. If that turn fails, no later turn gets it.
  It stays readable in the chat.
- A wake notice that is dropped before its turn never appears in the target
  chat, while the source chat still says that it was sent.
- The recall switch now does more than its name in the app says.
- Turning recall off for a bot also stops notices from other bots to it.
- Storage needs migration `0127`.
- Not run with a real AI CLI. Whether models send notices sparingly and treat
  received ones as data is unknown.

## Open questions

- Whether this ADR, with its drafted details, is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Subscribing to another chat, to learn when its work completes, fails or
  waits for an approval. Not part of this.
- Whether the name of the recall switch should mention notices.
- Whether the limits fit real use.
