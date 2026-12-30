# 0167 — Friends and asking a shared bot

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 3, `/friends` in every turn; a shared bot answers with its
  owner's tools.
- Item 3 superseded in part by [0223](0223-asking-through-your-bot.md)
  (proposed): mutual sharing suffices for bot eligibility.
- Item 1 superseded in part by [0210](0210-friends-across-engines.md)
  (proposed): Add friend also takes an address on another engine.
- Date: 2026-12-26
- Deciders: project owner (details pending)
- User direction: make adding friends, starting a chat and sharing bots
  easy to find. Let me ask my bot to contact a friend's bot and confirm
  before it sends the question.
- Supersedes the People label in [0163](0163-local-accounts-and-friends.md)
  item 4 and [0165](0165-people-and-node-controls.md) item 1. Extends
  [0159](0159-independent-accounts.md) item 4 and 0163 item 6. The new
  tool is a direct-chat exception to [0063](0063-group-chat-bots-with-direct-chat-tools.md).
- Item 1 superseded in part by [0180](0180-member-invitations-in-settings.md)
  (proposed): invitations and member management are in Settings →
  Administration → Members. The original decision below is unchanged.
- Item 2 superseded in part by [0192](0192-share-bots-when-starting-a-chat.md)
  (proposed): the profile manages existing access only.

## Context

Inviting someone to create an account, pairing another device of my own
and sending a friend request grant very different things. Picking a bot
can also change the audience: my own bots are private, but a friend's
bot answers where its owner can see. A request made in private isn't
consent to publish words the model chooses.

## Decision

1. Keep the icon beside Settings and `/chats/people`. Call it Friends.
   Add friend takes an exact local handle. Owners and admins can instead
   invite a new account by link. That pairs the new user's first device;
   it grants no friendship or bot access. Put member administration and
   independent engines under Settings → Connections.
2. Offer Message and Share my bots on a friend's profile. In New chat,
   distinguish private bots, friends and bots shared by friends. Include
   the owner when choosing their bot. Select more people for a group;
   no group name or new sharing grant is required to chat as people.
3. In a human's private app conversation with one bot, let that bot
   propose a question to a local friend's bot. Both bots must already
   be shared with the other person and the recipient bot must allow bot
   questions. Require a paired-device approval for the exact question,
   sender and destination, even on Auto. Recheck access before sending.
4. Post as the sending bot in the shared direct conversation. Return
   only the public response to the private turn. The requester still
   decides whether to pass an offer on to the other owner. The sending
   bot can neither confirm that offer nor decide a private request.

## Alternatives considered

- Use the existing private brief alone: it lets a person review their
  instructions, not the question a bot proposes in conversation.
- Treat a chat reply or an automatic tool approval as permission: neither
  reliably binds the person's choice to the audience and exact words.

## Consequences

The model can learn which shared bots it can ask. Both people can read
an approved question and the answer, and both may incur provider costs.
The bot could propose sensitive details or be misled by a reply. Review
[security limits](../security.md#asking-a-bot). The explicit private
brief remains a separate path without a final wording review. This adds
no access to bots on another installation.

## Open questions

None yet.
