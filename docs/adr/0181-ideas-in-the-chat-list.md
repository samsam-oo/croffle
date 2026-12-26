# 0181 — Ideas in the chat list

- Status: proposed
- Date: 2026-12-26
- Deciders: project owner (pending)
- Extends [0164](0164-dream-evidence-and-ideas.md) item 5.

## Context

[Dream ideas](../documents.md#ideas) expire within 24 hours. Someone who
chats every day may never open a bot's settings or [profile](0166-bot-profile-and-memory-browser.md)
in that time.

## Decision

Show one compact preview in the chat list only while ideas are available.
Show the bot's name and the first suggestion as plain text, with a count
when there are more. Open **Ideas** to review current suggestions grouped
by bot for this account. Keep the profile and settings available as before.

Use the same choices and confirmations as in settings. Opening the preview
does not act on an idea. Do not send alerts, post chat messages or keep a
review history. Leave each bot's nightly review and idea lifetime unchanged.

## Alternatives considered

- A count alone hides what the bot suggests.
- A separate row per bot can crowd chats out of view.

## Consequences

People can review suggestions without checking each bot separately. Anyone
who can see the open chat list can also see suggestion text, which may
reflect a private conversation.

## Open questions

None yet.
