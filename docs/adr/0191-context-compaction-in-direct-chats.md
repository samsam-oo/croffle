# 0191 — Context compaction in direct chats

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 1, automatic turns are part of the policy and continue the
  same conversation.
- Date: 2026-12-27
- Deciders: project owner (details pending)
- Owner direction: manage long conversations along the lines of
  [OpenMausBot's approach](https://github.com/milind-soni/OpenMausBot/blob/afa85dd7f063600eebb63c6ba9345b4130f33d61/docs/verification/context-compaction.md),
  with roughly six recent turns in the original words. Methodology only,
  not a source of code. The scope, controls, defaults and limits below
  are proposed, not owner decisions.
- Amended in part by [0300](0300-calm-floating-chat-layout.md) (proposed): on
  wide screens **Context** is beside Send, not beside the model.
- Amended in part by [0316](0316-compact-claude-turns-at-a-set-size.md)
  (proposed): the window the idle delays for Claude Code count from.

## Context

The chat you can scroll back through and the context a model can use are
not the same thing. Resuming the provider session for a chat and AI account
([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md),
[0034](0034-ordered-account-and-model-steps.md)) can hit a context limit
or fail because the CLI no longer knows the session. A new session with
just the latest question can miss a correction or repeat finished work.
[Automatic learning](0090-capture-consolidation-and-skill-learning.md)
serves a different purpose: details needed to finish this conversation
need not become facts the bot uses in other chats.

## Decision

1. Keep the same private direct chat in the app. Manage context separately
   for each AI account in it. Never prune the chat log or move a summary
   to another account on fallback. Leave groups, shared rooms, connected
   apps, channel answers and automatic turns out of this policy.
2. Report the CLI's latest context usage and window when known, not a
   running bill or an estimate from message length. Prefer native
   compaction. After a confirmed native compaction, do not send a second
   summary or present the old reading as current.
3. Offer two independent per-bot switches, both on by default. **Keep
   Warm** prepares a short-lived, single-use CLI for a matching next turn,
   not the previous turn's process or tool authorization. **Auto Compact**
   prepares a shorter context during idle time. Try a separate Claude Code
   session fork so a new message can take priority. Let Codex compact its
   own thread during chat; reserve an explicit in-place operation for a
   manual request with exclusive use of the chat. Discard stale results.
4. For a fresh start, summarize older completed exchanges incrementally on
   the same account, or use bounded excerpts if that fails. Prefer the
   last six completed user/reply pairs as written, including accepted
   [corrections](0065-steering-a-running-reply.md), within the input
   budget. Include references to open [tasks](0039-agent-history-task-skill-and-node-tools.md),
   not instructions to run them. Use the continuation once, before the
   new question. A compacted fork needs no additional summary. Do not
   compact the same point repeatedly or keep compacting automatically
   when it barely reduces usage.
5. Let the person inspect context with `/context` and request compaction
   with `/compact` in the app, without posting either to chat. If a
   resumed session is lost or overflows, allow one fresh attempt on that
   account with the available history, only before output or a tool call.
   Never retry a partly answered request to repair its context.

## Alternatives considered

- Rely on native compaction alone: leaves no independent way to resume a
  lost session and can put the wait for a summary on the next message.
- Send the full transcript every time: pays for repeated input, includes
  stale material and eventually exceeds the same limit.
- Keep the previous CLI process serving tools between requests: extends
  credentials intended for one attempt and risks crossing device or
  approval boundaries.

## Consequences

The original messages remain available even if compaction fails. Recovery
is lossy: a summary can be wrong, a very long exchange can be cut, and a
native operation controls what it retains. A prepared process costs memory
and cannot guarantee a provider cache hit. Background work can send text
and use paid quota even if nobody returns to the chat. A stored summary
needs the same protection as the chat, not the trust of a system prompt.
See [usage and limits](../ai-engines.md#context-in-long-chats) and
[security boundaries](../security.md#direct-chat-context).

## Open questions

- Which idle delays and usage thresholds best balance cost and the wait
  for the next reply on real accounts? See
  [proposed items](../../CONTEXT.md#undecided-and-proposed).
