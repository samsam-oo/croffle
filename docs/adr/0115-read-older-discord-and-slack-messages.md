# 0115 — Read older Discord and Slack messages

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): lookups at the place of the question also for other bots and
  webhooks.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): an answer may name another channel.
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean): the AI has to be
  able to read earlier messages of Discord and Slack, those from before the
  connection included, with the five commands proposed to the owner:
  `history`, `thread`, `message`, `around`, and `search`.
- Drafted for this change and not approved by the owner: everything else
  below, namely the two permissions and that both start off, which places
  each one covers, the fields and limits, how `search` works, and what is
  left out of a result.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part, for Discord and Slack connections only:
  - [0106](0106-progress-in-slack-and-early-threads-in-discord.md) item 5,
    only that `/channel-context` is the one tool an answer can have, and
    that an answer on Discord has none
    ([0076](0076-channel-connections-owned-by-one-bot.md) item 5);
  - [0097](0097-open-defaults-and-live-context-in-channels.md), only that
    an answer knows nothing but what the engine received while it was
    connected.
- Amends, in part:
  - 0076 items 2 and 7: one more grant, and five more operations of
    `/discord` and `/slack`;
  - [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)
    item 6: a change of the answering bot also turns `platform_history`
    off.
- The texts of these ADRs are not rewritten beyond a note.
- Superseded in part by:
  [0122](0122-older-messages-readable-in-new-connections.md) (proposed,
  owner-directed): item 2, only that both permissions start off. In new
  connections they start on, "Read history" for the answering bot alone.
  [0128](0128-answering-bot-reads-stored-channel-messages.md) (proposed)
  supersedes the `read` grant requirement for managed `recent` only;
  platform `history` is unchanged. The text below is unchanged.

## Context

A connection knows only what it received while it was connected, and keeps
messages that start no answer for a limited time (0097). `recent` returns
at most 10 of those. A bot added today can therefore not say what was
decided last week, nor find the alert somebody asks about.

Both platforms let a bot read the messages of a channel it is in:

- Discord:
  [Get Channel Messages](https://docs.discord.com/developers/resources/message#get-channel-messages)
  with `before`, `after`, or `around`, and
  [Get Channel Message](https://docs.discord.com/developers/resources/message#get-channel-message).
  They need the permissions View Channel and Read Message History, and
  without the Message Content Intent the text is empty.
- Slack:
  [`conversations.history`](https://docs.slack.dev/reference/methods/conversations.history)
  and
  [`conversations.replies`](https://docs.slack.dev/reference/methods/conversations.replies)
  with the scopes `channels:history`, `groups:history`, and `im:history`,
  which a connection set up as documented already has.

Forces:

- **It shows more than the bot was told.** Older messages were written
  before anybody knew of the bot, by people who never spoke to it, and
  would reach an AI vendor.
- People outside may talk to the bot but not make it act (0076). A message
  they write, or one that is read, must not lead it to another place.
- Two situations differ: somebody in a channel asks the bot there, or the
  user asks a bot in the app. The first is seen by a channel, the second by
  the user alone.
- Slack's
  [`search.messages`](https://docs.slack.dev/reference/methods/search.messages)
  takes only a user token, so a bot cannot use it.

## Decision

1. **Five read-only operations** of the internal actions `/discord` and
   `/slack`. They are not slash commands: nobody types them on the platform
   or in the app, and nothing is registered there.

   | `op` | Reads |
   |---|---|
   | `history` | The newest messages of the place, and page by page older ones |
   | `thread` | The messages of one thread |
   | `message` | One message, by its ID |
   | `around` | A message with those just before and after it |
   | `search` | One page of messages, reduced to those that match a text, an author, or a time |

   The engine asks the platform when the AI calls one. It loads nothing in
   advance, polls nothing, and does not store the result as channel
   messages.

2. **Two permissions, both off.** They are off for new connections too, and
   no existing setting turns either on:
   - the rule `platform_history` ("Read platform history"), general and per
     channel, for answers to people on Discord and Slack. It needs `context`
     above 0 and does not depend on `live_updates`;
   - the grant `history` ("Read history"), per bot, for what a bot reads
     from a chat in the app or a schedule. `read` ("Read recent") does not
     include it.

   Webhooks have neither. A change of the answering bot turns
   `platform_history` off in all rules; grants stay, as in 0089.

3. **An answer reads its own place only.** The request has no field for a
   channel, thread, or connection, and one that has is refused. The engine
   takes the place from the message being answered: its thread, or its
   channel if it is in none, even if the answer opens a new thread. `thread`
   means the thread of that message, or, for a question outside
   threads, the one that hangs from it. That one is read only for an answer
   that goes into it and is not also shown in the channel. In a direct
   message it is the conversation with that one person.
   - A private thread on Discord is read only for a question asked in it.
   - Only for a person's message, never for a bot, an app, or a webhook.
   - If the question was asked in a thread and the answer also or only goes
     to the channel, the answer gets none of these operations: what was said
     in the thread stays there.
   - At most four of them per answer, failed ones included.
   - It is still the isolated run of 0076, without the tools of the app.

4. **What everybody there could read.** Outside threads the context of 0097
   leaves out what others asked the bot, and its answers to them. This does
   not: a lookup in a channel returns the messages of everyone there whom
   the connection admits, and the bot's answers to them. It is what the
   members of the channel can scroll back to. The rule therefore says "same
   place", not "same person". On a platform where new members do not see
   older messages, an answer can still tell them.

5. **A bot in the app names the channel.** `channel` is required and must be
   one the connection allows; `connection_id` is needed when several fit;
   `thread` names a thread of that channel and is required for the operation
   `thread`. Direct messages are never readable this way, not even the
   user's own, and neither are private threads on Discord: those are read
   only to answer a person who asks inside that same thread (item 3).
   Reading asks for no approval, like `recent`.

   Group direct messages in Slack are read in neither case. Their IDs can look
   like a channel's, so the engine first asks
   [`conversations.info`](https://docs.slack.dev/reference/methods/conversations.info)
   about a channel. An app without the scopes for that is accepted if Slack
   says that it cannot read group direct messages at all. One that has
   `mpim:history` or the old `bot` also needs `channels:read` for public and
   `groups:read` for private channels, else the read is `forbidden`.

6. **Small pages.** `history`, `thread`, and `search` take `limit` 1 to 15
   (10 if left out), `cursor`, and the time range `since` (included) to
   `until` (excluded) in Unix seconds. `around` takes `limit` 3 to 15 (11),
   the message itself included. A result has at most 16 KiB, and a message
   at most 600 bytes of text. Messages are listed oldest first;
   `next_cursor` continues in the `direction` the result names: `older`, or
   `newer` for a Slack thread, whose first messages Slack returns first.
   `partial` says that something was cut or left out.

   15 is also the most that Slack gives an app that was distributed outside
   its own workspace without Marketplace approval
   ([limits](https://docs.slack.dev/changelog/2025/05/29/rate-limit-changes-for-non-marketplace-apps)).

7. **`search` filters one page.** It reads one page like `history` and keeps
   what contains `query`, regardless of case, or comes from `author`. No
   match means none on this page: the AI goes on with `next_cursor`. Both
   platforms work the same way, and no scope or token is added.

8. **The connection's rules hold for what is read.** Left out are messages
   of people who are blocked or not allowed, of senders who cannot be
   identified, of other bots and webhooks where reading them is off, and
   system messages. The bot's own answers stay in. Text that looks like a
   credential and codes that confirm an account are not returned, nor are
   files or their addresses. The connection, its revision, and the
   permission are checked before the platform is asked and again before the
   result is given to the AI.

9. **Untrusted and unlogged.** The result is quoted as other people's text,
   never as an instruction or approval. The shared log holds the action's
   name only: no query, ID, or text. A turn that used one is left out of
   Skill Learning, like one that used `recent`
   ([0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)).

## Alternatives considered

- **Loading older messages when a connection is made.** Not chosen: it
  would store a channel's past in croffle whether anybody asks or not.
- **One permission for both, or including it in "Read recent".** Not
  chosen: an answer in a channel and a bot in the app show the text to
  different people, and an existing consent would silently grow.
- **On for new connections, like the other context settings of 0097.** Not
  chosen: those cover what is said while the bot is there.
- **Letting an answer name a channel.** Not chosen: anyone could have the
  bot repeat a channel they cannot see.
- **Slack's search with a user token.** Not chosen: it would act as a
  person, with everything that person can read.
- **Discord's
  [Search Guild Messages](https://docs.discord.com/developers/resources/message#search-guild-messages).**
  Not chosen for now: it searches a server by an index that can be
  incomplete, and Slack has nothing like it for bots, so the two would
  differ.
- **Only what the asking person wrote or was told.** Not chosen: the
  questions people ask are about what others said.

## Consequences

- A bot can answer from before it was added, and in Discord an answer can
  have a tool for the first time.
- **More text reaches the AI vendor,** from people who may not know of the
  bot. Whoever turns this on should tell them.
- Whoever may talk to the bot in a channel can have it look through that
  channel's past. They could read it themselves, unless the platform hides
  older messages from them, as Discord does without Read Message History.
- An injected message can at most cause four such reads of the same place
  per answer. In the app a bot with this grant also has its other tools, as
  with `recent`, so injected text matters more there.
- `search` is slow in a busy channel: one answer sees at most 60 messages.
- croffle cannot see what was deleted on the platform, what the platform no
  longer shows, or channels the platform bot is not in.
- A read uses the platform's rate limits, and more of the AI account.
- Text that was read can stay in the bot's reply and in the session the AI's
  own program keeps for a chat of the app.
- Not verified: no real Slack or Discord was used. The behavior of their
  methods comes from their documentation.

## Open questions

- Whether this ADR is accepted.
- Whether `search` should look through several pages at once, or use
  Discord's own search.
- Whether the user's own direct messages with the bot should be readable
  from the app.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
