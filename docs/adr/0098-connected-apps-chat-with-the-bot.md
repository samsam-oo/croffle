# 0098 — A connected app chats with its bot like the user does

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): `/manage` and everything else left out also works in the chat of
  a connected app.
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean): an AI app that
  talks to its bot over MCP must get exactly what an ordinary conversation
  with that bot gives, the same in every way. A separate review, or an
  answer made only from memory, is not that.
- Drafted for this change and not approved by the owner: everything else
  below, namely the consent, turning the permission off for existing
  connections, one chat per connection and its title, the form of the
  answer, the checks, and the labels.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0077](0077-external-ai-apps-connect-to-a-bot.md) item 3, only that
    chats, SOUL, USER, tools, and nodes are out of reach for `ask`; all of
    item 4; and the alternative "`ask` as a normal chat turn", which is now
    chosen;
  - [0093](0093-connected-apps-read-the-bots-live-knowledge.md) item 2, and
    items 1, 4, 5, and 6 only as far as they are about `ask`. What
    `knowledge:read` gives to `search_knowledge` stays.
- Amended in part by:
  [0118](0118-permission-to-manage-croffle-per-bot.md) (proposed): item 1
  has one exception. The bot cannot use `/manage` in a reply to a connected
  app, also if it has the permission. The text below is unchanged.
- Superseded in part by:
  [0119](0119-no-separate-profile-or-notes-for-connected-apps.md)
  (proposed): item 6, only that `search_knowledge` also searches published
  notes, which became documents. The text below is unchanged.
- Amends [0065](0065-steering-a-running-reply.md): no steering by or into
  a reply to a connected app (item 2).
- Builds on [0046](0046-automatic-approval-by-default.md) and
  [0053](0053-approval-settings-per-bot.md) (approvals),
  [0074](0074-flat-chats-folders-and-a-helper-model.md) (Chats), and
  [0090](0090-capture-consolidation-and-skill-learning.md) (automatic
  learning). None of them gets an exception for connected apps.

## Context

Under 0077 a question from an app got one isolated run without tools or
memory of the question before. 0093 added MEMORY and documents to that
run. The result was still a different, lesser bot than the one the user
talks to: it knew neither the user nor the conversation, could look nothing
up, and could do nothing.

Forces:

- 0077 kept private context and tools away from outside apps because their
  text is untrusted. That risk does not go away. It is now taken on
  purpose, by the user, for one app and one bot.
- Approvals are `auto` unless the user changes them (0046), so most actions
  of a turn run without anyone looking.
- Nobody who approved "ask the bot questions" before this approved a bot
  that acts.

## Decision

1. **An ordinary direct chat (owner-directed).** `ask` sends the app's text
   to the bot along the same path as a message the user types. The bot
   answers with everything a direct chat has: SOUL, the shared USER
   profile, MEMORY, its documents, tasks, and skills, the conversation so
   far, its tools with nodes, browser, MCP servers, connected accounts,
   schedules, and other bots, its model and account steps, its approval
   settings, and automatic learning. The bot gets no other instructions and
   nothing is filtered out for the app. A typed command such as `/run`
   works as it does for the user.

2. **One chat per connection.** The first `ask` creates a direct chat of
   the chosen bot, and every later one continues it. It is titled "MCP ·"
   and the app's name, and is an ordinary chat in Chats: the user reads it
   along, writes in it, stops a reply, and decides approvals there. The app
   names no chat, bot, or device in its call; all three come from the
   connection. It cannot open another chat. Messages count as sent by the
   device that approved the connection. The user can rename or archive the
   chat like any other. An archived one stays archived and is still the one
   the next `ask` continues. Connecting again starts a new chat.

   One thing differs from other chats
   ([0065](0065-steering-a-running-reply.md)): a message of the app never
   steers a running reply, and nothing steers a reply to the app. What is
   sent there meanwhile, by the app or the user, waits for a reply of its
   own, so that the app gets the answer to exactly its message.

3. **The answer.** `ask` waits for the reply and returns
   `{"id","answer","session_id"}`: the event number of the app's message,
   the whole final text, also when the chat shows it in several parts, and
   the chat's number. A typed command returns its result as the answer. One
   that needs approval returns at once with an empty answer,
   `"status":"approval_pending"`, and `approval_id`; the user decides in
   croffle, and the result shows only in the chat. While the bot is busy
   there, the message waits in line. Limits are those of a chat: 8 messages
   waiting or running, the user's included, and 61 minutes, which for `ask`
   include the wait. The 80 seconds, the short answer, and the
   30 questions per hour of 0077 are gone. If the app stops waiting, the
   bot goes on and its answer is in the chat. Questions and answers are in
   the chat only: nothing is added to the "App inbox". What is there from
   before stays.

4. **A consent of its own.** `questions:ask` alone carries all of this;
   `knowledge:read` is not needed. Therefore:
   - it starts **unchecked** on the consent screen, set apart from the
     other permissions, and says in plain words that the app chats as the
     user does, that actions can run without asking, that memory can be
     read and changed, and that what the bot says goes to the app and its
     AI provider;
   - the engine accepts it only with `"enable_chat":true`, in the consent
     answer and, under "Manage", when it is turned on where it was off. A
     page from before the upgrade cannot grant it by accident;
   - migration `0058` turns it off once for every existing connection. The
     connection, its tokens, its other permissions, and everything
     exchanged stay, and the user can turn it on again under "Manage"
     without a new sign-in. Sign-ins that asked for it and were not
     finished have to be started again.

5. **Ending it.** The connection and the permission are checked before a
   message is accepted, again when its turn comes, while the reply runs,
   and before the answer is returned. Turning the permission off,
   disconnecting, or revoking the approving device stops a waiting or
   running reply, also if the permission is turned on again right away.
   Approvals the bot asked for expire with their reply; a typed command
   already waiting for approval stays for the user to decide. A message
   still in line stays in the chat unanswered. Nothing is started a second
   time, and what already ran is not undone: a typed command already sent
   to a node runs to its end, and schedules and work given to other bots go
   on, since they belong to the approving device; revoking that device
   removes its schedules. The chat stays with everything in it, and goes on
   when the permission is turned on again.

6. **Searching stays separate.** `search_knowledge` with `knowledge:read`
   works as in 0093: a direct search in MEMORY, documents, and published
   notes without a model run. The permission limits only that search. It is
   no limit on what the bot may use or say in the chat. Leaving it off does
   not keep knowledge from an app that may chat.

7. **The other tools keep their purpose.** Messages, submitted information,
   and task requests still wait for the user in the "App inbox" and run
   nothing.

## Alternatives considered

- **The isolated run with more context, as in 0093.** Rejected by the
  owner: it stays a different bot.
- **The chat without tools, or read-only.** Not chosen: it is not what a
  direct chat is, and a bot that cannot look things up answers worse.
- **Manual approval for everything an app causes.** Not chosen: the same
  bot would behave differently by who asks. The user can set the bot to
  Manual, or connect the app to a bot of its own.
- **Requiring `knowledge:read` as well, or a new permission beside
  `questions:ask`.** Not chosen: the first would suggest that knowledge
  stays closed without it, and the second would leave two ways to ask.
- **One chat shared by all apps, or the bot's existing chat.** Not chosen:
  apps would read each other's conversation, or the user's.
- **A new chat for each question.** Not chosen: there would be no
  follow-up questions, and Chats would fill up.
- **Keeping the permission for existing connections.** Not chosen: they
  were approved for answers without tools.

## Consequences

- An app gets the whole bot. Asking it to continue earlier work, look
  something up, or do something works as in croffle.
- **An app with this permission can act through the bot.** With approvals
  on Auto, the default, its text can lead to commands on nodes, input on a
  screen, use of the sites a bot is signed in to, calls to connected
  accounts, schedules, and work for other bots, with nobody watching. The
  text may come from a web page or repository the app has read. Consent and
  the bot's approval settings are the protection, not a filter.
- **What the bot can see, the app can ask for,** the USER profile included,
  which belongs to every bot. It reaches the app and its AI provider and
  cannot be taken back. An app cannot open another chat, but the bot can
  repeat what it remembers from one.
- **What an app says can stay.** The bot may write it to MEMORY, documents,
  USER, or SOUL, and automatic learning, which writes only MEMORY, topic
  documents, and disabled skill drafts, takes the app's words for the
  user's. It then reaches other chats and outlives the connection.
- Every active device sees the chat, and its messages look like those of
  the approving device. Only the title says that an app wrote them.
- With approvals on Manual, an `ask` waits until someone decides. The app's
  own time limit may be shorter. The work goes on without it, and asking
  again is a new message, not a repeat of the old one.
- Each `ask` costs what a chat message costs, automatic learning included.
- Someone who copies an app's tokens can do all of this until the
  connection ends.
- A bot made for the app, with approvals on Manual, narrows what it can do.
  It still shares the USER profile.
- Not run against a real AI app or a real model with an app's messages.

## Open questions

- Whether this ADR is accepted.
- Whether messages from an app need a mark of their own in the chat.
- Whether automatic learning should treat an app's words as the user's.
- Whether an app should be able to have more than one chat.
- Whether a connection needs a limit of its own on how much it may ask.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
