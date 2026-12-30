# 0199 — Provider web search and source reading

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 1, web search in every turn of a chat or channel.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): also in Discord and Slack answers.
- Amended in part by [0335](0335-same-tools-and-prompt-for-every-run-of-a-session.md) (proposed): also in automatic turns of the user's own chats.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Superseded in part by
  [0283](0283-native-web-operations-outside-the-burst-limit.md) (proposed):
  item 2, a reported operation counts only toward the total of 200.
- Owner direction: let Codex and Claude Code search the web and read
  sources, show the query and sources in chat, and keep approvals and
  the audit trail. Keep the bot's browser for signed-in or interactive work.
- Amends [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md)
  item 10 and [0023](0023-agent-channel-tools.md) item 2 only for these
  built-in tools. Extends [0053](0053-approval-settings-per-bot.md) and
  [0100](0100-safe-details-and-elapsed-time-of-tool-steps.md).

## Context

Reading public sources need not open the bot's persistent
[browser](0079-browser-for-bots-on-a-node.md). But a CLI can report a
search or read after it has already happened. A card then would not give
anyone a chance to prevent it.

## Decision

The following details are proposed:

1. Offer Codex live `web_search` or Claude Code `WebSearch` and `WebFetch`
   only for a paired user's own direct or bot group chat, with **Computer
   use** on Auto at launch. Add no other tools. On Manual leave these off;
   `/browser` still asks before each action.
2. Count reported operations against the reply's tool limits. Stop at the
   first excess web report rather than trying to refuse a completed call
   ([0158](0158-tool-call-bursts-and-chat-rendering.md) item 1). Once a
   web operation starts, do not repeat the attempt on another account. Show
   completed operations as tool steps with a checked query and source host
   names where available, never raw results. Ask the model to cite original
   links in its reply.

## Alternatives considered

Using only `/browser` requires a browser even for public research.
Enabling the CLI tools on Manual would bypass the user's choice to be asked.

## Consequences

Search terms may leave the engine and persist in chat. Claude Code can
fetch from the engine's network. Filtering the reported details cannot
block a request. See [security limits](../security.md#provider-web-search)
and [operation](../ai-engines.md#provider-web-search). Behavior with live
providers is unverified.

## Open questions

Should public research have its own permission separate from Computer use?
