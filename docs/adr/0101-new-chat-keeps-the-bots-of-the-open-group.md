# 0101 — New chat keeps the bots of the open group chat

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user reported (summarized) that "New chat",
  pressed in a group chat with two bots, chose only one of them, and asked
  that both be chosen.
- Drafted for this change and not approved by the owner: everything else
  below, namely the order, when a chat counts as open, and when a draft is
  left alone.
- Implementation: this record states the contract. It does not say that
  the contract is implemented or tested.
- Supersedes, in part:
  [0074](0074-flat-chats-folders-and-a-helper-model.md) item 4, only that a
  draft started from a group chat is to its lead alone, and the consequence
  that writing to the same several bots again always means choosing them
  again. Its text is not rewritten beyond a note.
- Builds on: [0085](0085-lead-answers-and-may-bring-in-others.md) item 10
  (no account or model choice for several bots).

## Context

[0074](0074-flat-chats-folders-and-a-helper-model.md) starts a new chat to
the bot of the open chat, and for a group chat to its lead. Whoever goes on
to a new subject with the same bots had to add all the others again, and
could easily write to the lead alone without noticing.

The owner also decided there that a group exists only as a conversation and
that "To" offers no saved or earlier sets of bots. That stands.

## Decision

1. **Everyone in the open group chat (user-asked; order drafted).** "New
   chat", by its button or a shortcut, starts an empty draft to all bots of
   the open group chat: the lead first, exactly once and wherever it stands
   among the members, then the others in the chat's own order. The lead
   therefore leads the new chat too. From a direct chat the draft is to its
   one bot, as before. "To" can be changed before sending, as in any draft.
2. **What counts as open (drafted).** The chat that stays open behind the
   list on a phone counts. With no chat open, or when the page is opened
   directly at `/chats/new`, the draft starts with one bot as in 0074.
   Several bots are never taken from the newest activity or from an
   archived chat.
3. **A draft in progress is left alone (drafted).** While it holds text or
   is being sent, "New chat" returns to it with its text, recipients, and
   model unchanged. Pressed on the draft itself, it changes no choice made
   there, even without text.
4. **Only the choice of bots is taken over.** The new chat gets no message,
   title, folder, or model choice from the open one. It has its own history,
   is created by its first message, and changes nothing in the open chat.
   No set of bots is stored or suggested, and the engine, the API, and the
   database do not change.

## Alternatives considered

- The lead alone, as in 0074: replaced; it dropped bots without saying so.
- Saved groups or a list of earlier sets of bots: not reconsidered; the
  owner rejected them in 0074.
- Taking over the bots of the newest group chat when none is open: not
  chosen; it would address several bots the user is not looking at.

## Consequences

- Going on with the same bots takes no extra choice. Writing to only one of
  them from a group chat now takes one: pressing that bot under "To".
- A new chat started from a group chat shows no account and model choice,
  since it is to several bots.
- As in any group chat, only the lead answers a message without a mention,
  so more bots under "To" do not by themselves mean more replies.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
