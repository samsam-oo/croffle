# 0144 — Discord conversations feed automatic learning, and no account linking

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- Owner direction, 2026-12-24 (summarized from Korean):
  - remove the verification of the user's own channel account, and the
    restrictions that were invented around it;
  - by default the AI judges who is speaking and what to remember;
  - conversations in Discord have to take part in automatic learning;
  - add no new restrictions, and do not impose memory restrictions that the
    user did not choose, also not silently when the answering bot changes;
  - Discord can be the user's own chat with the bot. Whoever writes there is
    not to be taken for a third party in advance. The AI gets the display name
    together with the sender's ID where there is one, as context and not as
    proof of identity.
- Drafted for this change and not approved by the owner: everything else
  below. That includes which exchanges count, that Slack is left out, how
  facts are attributed, what becomes of connections set to "Only me", that
  "MCP setup" on Auto now covers everybody whose request the bot may take, the
  table, and both migrations.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part (their texts are not rewritten beyond a note):
  - [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md)
    item 6, that changing the answering bot turns memory and profile off;
  - [0097](0097-open-defaults-and-live-context-in-channels.md) item 6, only
    the scope `owner`, and item 7 as a whole;
  - [0129](0129-open-memory-and-full-context-by-default.md), only that a
    connection can be restricted to a confirmed owner, and that changing the
    answering bot resets memory and profile;
  - [0133](0133-explicit-memory-from-channel-turns.md) item 1, only that an
    explicit request is needed to remember something, and item 3, for
    Discord as a whole and for Slack only as far as the bot writes during its
    own answer;
  - [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
    item 4, only that Auto needs the user's confirmed account;
  - [0090](0090-capture-consolidation-and-skill-learning.md) items 3 and 8
    and [0109](0109-automatic-learning-on-by-default-and-set-per-bot.md),
    only that channel conversations are always left out.
- Amends, in part:
  [0104](0104-the-ai-manages-croffle-itself.md) item 2: `change_channels` has
  no `link` and `unlink` any more.
- Unchanged: who may talk to a bot and where, the memory and profile switches
  and opt-outs, a bot's "Automatic learning" settings, its approvals, "Manage
  croffle", signing in on a paired device, how devices and nodes pair, and
  that channel messages stay out of the app
  ([0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)).

## Context

Under 0097 the user proved which Discord or Slack account was theirs with a
code, and 0140 reused that proof. Since 0129 the notes are open to everyone
the bot answers, so the proof protected little, but its rules remained: the
bot was told not to assume who it was talking to, and saved something only
when asked explicitly.

A user who talks to their bot mainly in Discord therefore had a bot that
learned nothing from it and answered "who am I?" with a refusal, although the
platform names the sender of every message and the user had told it before.

Forces: several people can write in one channel, so a fact has to stay with
the person it is about. Display names can be changed at will. What is
remembered reaches the bot's other conversations.

## Decision

1. **No account linking (owner-directed).** The code, the routes and
   `/manage` operations `link` and `unlink`, the field `linked_user`, and
   "Your account" in Settings are gone. Migration `0079` drops the linked
   accounts and pending codes. A message `croffle link …` is an ordinary
   message.

2. **The AI judges who is speaking (owner-directed; form drafted).** Each
   answer in Discord or Slack gets the sender's platform ID, and in Discord
   also the display name, or else the user name, where the message has one.
   Earlier messages quoted beside it carry the ID alone. The bot is told that
   the sender may be the user in an everyday chat or somebody else, and to judge
   that from the conversation, the ID, and the notes it may use there. A name or
   ID is context: it admits nobody, approves nothing, and proves nothing about
   the person at the keyboard.

3. **The AI judges what to remember (owner-directed).** While it answers, the
   bot may keep what will matter later without being asked, where the MEMORY
   setting and app tools are on, naming the person by platform and ID. What it
   takes for the user's own words about themselves it may put in USER, where
   the profile setting is on. Changing SOUL still follows an explicit request
   and its own approval setting.

4. **Discord feeds automatic learning (owner-directed; conditions drafted).**
   An exchange counts when a person wrote to the bot in Discord, in a server
   or directly, and the bot's answer was posted. Both texts come from the
   `channel` events already stored; no copy is made.

   | Never counts | Why |
   |---|---|
   | Messages the bot only read along | Nobody addressed the bot |
   | Failed, stopped, or held-back answers | There is no finished exchange |
   | Other bots and webhooks | They are not people |
   | Slack, Telegram, and incoming webhooks | Not part of the direction |
   | Anything answered before the upgrade | Nothing is read back |

   Capture additionally needs that the connection's MEMORY setting covered
   that person in that place when the answer was posted. Skill Learning does
   not depend on that setting. The bot's own switches "Learn memories" and
   "Learn skills" hold for Discord as for direct chats, and so do the quiet
   time, limits, and checks of 0090 and 0109.

5. **Facts keep their speaker.** Capture gets the sender ID with each Discord
   exchange. It may keep what people say about themselves, such as their work
   or interests, and not only facts about the bot's work. Every note from
   Discord begins with that ID, which the engine adds where the model left it
   out, so that it is not taken for a fact about somebody else. The display
   name is not sent to Capture. The notes go to MEMORY and topic documents.
   Capture still never writes USER or SOUL.

6. **Old "Only me" settings do not open up.** Migration `0079` turns the
   scope `owner` into `selected`, with the account linked until then, or with
   nobody where none was linked. The engine refuses `owner` from then on. The
   other scopes, people, and switches stay as they are.

7. **"MCP setup" on Auto means Auto there too.** With "Manage croffle" and app
   tools on, a request from Discord or Slack to add an MCP server by URL, for
   the answering bot alone, runs without an approval when the bot's "MCP
   setup" is Auto, whoever may use the bot there. It is made for the
   connection's sponsor device. On Manual, the default, it waits in "Channel
   approvals" as before. Starting a sign-in always needs a person at a paired
   device.

8. **Changing the answering bot keeps the memory settings (owner-directed).**
   MEMORY, profile, the people they are for, and the choice for channels stay
   as configured, in every channel's own rules too. The new bot uses its own
   MEMORY and SOUL. As before, "Read platform history" is turned off, the kept
   messages are removed, and running conversations end, so the new bot gets
   none of the old one's context.

9. **Storage.** Migration `0080` adds `croffle.discord_turns`: the cursors of
   the answer and of the message in the event log, the sender's ID, and
   whether MEMORY was allowed. It is written together with the posted answer
   and never sent to the app.

## Alternatives considered

- **Keeping the link as an option.** Not chosen: the owner asked for its
  removal, and a second way to decide who gets the notes is one more thing to
  understand.
- **Treating every sender as the user.** Not chosen: in a shared channel facts
  about several people would become facts about one.
- **Opening "Only me" to everyone in the upgrade.** Not chosen: someone chose
  it to keep the notes private.
- **Learning from everything the bot reads along.** Not chosen: people who
  never spoke to the bot, and alerts by strangers, would fill MEMORY.
- **Copying Discord messages into an ordinary chat.** Not chosen: they would
  appear in the app, against 0087.
- **Writing USER from Discord automatically.** Not chosen: USER describes one
  person and reaches every bot.
- **Slack in the same step.** Not evaluated in depth; the direction names
  Discord.

## Consequences

- The bot can answer in Discord from what the same person told it earlier in
  another channel or a direct message.
- **What someone tells the bot in private can surface elsewhere.** A note from
  a Discord direct message is part of the bot's MEMORY. It reaches its chats in
  the app and, by default, answers to other people in Discord and Slack. The
  Discord ID in a note says whom it is about; it does not hide it from anyone.
- **Whoever may talk to the bot can shape what it remembers,** and through
  Skill Learning how it works later. The quote that Capture demands proves
  only that the person wrote those words. With the defaults a learned skill
  becomes active unread.
- The AI can take one person for another, above all by the display name. The
  ID in the notes makes that less likely, not impossible. If it takes somebody
  for the user while it answers, it may write that person's facts into USER,
  which every bot reads.
- After a change of the answering bot, the new bot's MEMORY is open at once to
  the same people as the old one's was.
- With "MCP setup" on Auto, everybody allowed in a channel can connect the bot
  to a server of their own. With "MCP tools" on Auto too, the bot may send
  data there unseen. Before, this was limited to one confirmed account.
  Whoever chose Auto then gets the wider meaning with the upgrade.
- More model calls: Discord conversations now cause reviews on the bot's
  account. A review that a newer reply overtakes writes nothing and is repeated
  after 15 minutes without counting as a failure, so a bot that is always busy
  learns late and pays for the repeats.
- Text from Discord stays hidden in the app, but notes made from it can appear
  there in the bot's replies.
- Notes already made stay when a switch is turned off, and when the
  connection is removed.
- Not verified: no real Discord, Slack, or AI CLI was used, and how well real
  models tell speakers apart or choose what to keep is unknown.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether Slack conversations should take part as well.
- Whether notes from direct messages should stay out of shared channels.
- Whether people in Discord should be told that the bot remembers.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
