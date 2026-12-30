# 0151 — Built-in guides for Discord and Slack answers

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): webhooks and other platform bots get app tools too.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): `manage` replaces `channel-setup`.
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24: answers in Discord and Slack should also stop
  carrying the full tool reference, and read it by name when they need it, as
  chats in the app do.
- Drafted for this change and not approved individually: everything specific
  below, namely the size limit, what the short description says, and the
  guide `channel-setup` with its name.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Supersedes, in part (its text is not rewritten beyond a note):
  [0135](0135-built-in-guides-read-when-needed.md) item 5, that channel
  answers keep the full description, and in item 2 only that the guides share
  their text with such a description. There is no full description any more.
- Unchanged: chats in the app, direct and group, with their core text and
  tool description; the 14 guides, `manage`, and the guides of the providers;
  who gets app tools and what an answer may do
  ([0129](0129-open-memory-and-full-context-by-default.md),
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
  [0144](0144-discord-learning-without-account-linking.md)).
- Amended in part by:
  [0276](0276-built-in-guides-for-help-and-project-checks.md) (proposed), only
  item 1: the description names two more guides.

## Context

[0135](0135-built-in-guides-read-when-needed.md) made the text of app chats
short and left one exception. An answer to a person in Discord or Slack with
app tools does not get the core text that names the guides, so it kept the
reference of every action in the tool's description. That reference went to
the AI vendor with every such answer, also with a greeting.

Forces:

- The description is the only text about the tool that every one of these
  answers gets, so it has to name the guides itself.
- The guides are written for the app too. Some of what they say, such as
  choosing a channel or asking with `/ask`, does not hold in a channel.
- What a channel may do with `/manage` is much less than the guide `manage`
  describes.

## Decision

1. **A short description that stands alone.** An answer to a person in Discord
   or Slack with app tools gets one fixed description of the `croffle` tool, at
   most 4 KiB. It says how to write an action, which guide belongs to which
   work, how to read one with `/skill` and continue a long one, and the rules
   that hold without reading anything: approvals and refusals, unclear
   outcomes, secrets, untrusted content, and a service's `/mcp` tools before
   its web page or the screen.

2. **The same guides, read when needed.** The AI reads the exact request of an
   action before it first uses it, for example with
   `/skill {"op":"read","name":"browser"}`. A plain answer needs no guide.

3. **The channel's own instructions come first.** Where a guide says something
   that is meant for the app, the instructions of the answer win. The place it
   answers in, the sender, and the message stay fixed by the conversation, and
   `/ask` stays unavailable.

4. **A guide of its own for setup from a channel.** `channel-setup` holds what
   the description said about `/manage` there: adding a remote MCP server for
   the answering bot, and starting its sign-in. It is a fixed text of the
   engine like `manage`: every bot can read it by name, no list names it, and
   it allows nothing. "Manage croffle", app tools, "MCP setup", and the person
   who signs in decide as before. `manage` stays the guide for the app.

5. **Answers without app tools do not change.** With app tools off, an answer
   keeps its few lookups with their own description, or has no tool at all.
   Webhooks and other platform bots get no app tools. None of these can read a
   guide.

6. **Reading a guide does not fix an answer in place (drafted).** A successful
   `/skill` `read` is a lookup. On its own it does not prevent the one time an
   answer may start over when a message is edited meanwhile, where the settings
   allow that. Once any other app action was attempted, the answer is not
   started over, as before.

7. **Nothing else about an answer changes.** Each one still runs in a new
   session of its own, with the same context, memory and profile settings,
   grants, and approvals.

## Alternatives considered

- **Keep the full description.** Not chosen: it is sent with every answer and
  grows with every feature.
- **Give channel answers the core text of the app.** Not chosen: much of it is
  about chats in the app, and the answer has instructions of its own.
- **Send them to the guide `manage`.** Not chosen: almost everything in it is
  refused in a channel.
- **Put the setup steps into the guide `channels`.** Not evaluated in depth:
  that one is about reading and posting.

## Consequences

- An answer that needs no special feature sends less fixed text. One that does
  makes an extra tool call for each guide, and since every answer starts a new
  session, the next one has to read it again. The effect on time and cost was
  not measured.
- Using a guide depends on the model. One that skips it may get a field wrong
  and be answered with a fault code, or miss advice that is not enforced. The
  engine's own checks do not depend on it.
- A new feature needs its guide, and its name in both the core text and this
  description.
- No database, API, or app change.
- Not verified: no real AI CLI, Discord, or Slack was used with it.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- How reliably models read the right guide first in a channel, in Korean and
  English.
