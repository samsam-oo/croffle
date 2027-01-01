# 0423 — Node coding workers over ACP

- Status: proposed
- Date: 2027-01-01
- Deciders: project owner (direction); implementation choices drafted

## Context

A bot can delegate coding without changing its own model or keeping the
originating turn open. A long session may be relevant to several chats.

## Decision

Owner direction: Croffle is the ACP client. Start with Claude Code on a
node. Support follow-ups, progress, questions, permissions and stopping.
Ask the bot about implementation choices first; keep product, cost, taste,
deployment, push and deletion decisions with the user. Use existing command
approval settings. Wake the bot once on unread completion. Fetch long step
bodies separately from the timeline.

Draft: use [ACP v1](https://agentclientprotocol.com/protocol/v1/initialization)
with [claude-agent-acp 0.120.1](https://github.com/agentclientprotocol/claude-agent-acp/tree/0c7c1c053dfd69ebf7d984efb4c068d5a5090eb8)
over stdio. Require shell and files grants. Limit bot answers to three and
record the reason. Link by ID; linking does not delegate authority. Notify
the original chat through the ordinary turn scheduler. Migration `0210`
uses [0373](0373-workspace-row-security.md) isolation. Use named
[app methods](../rpc.md#coding-workers), not another socket.

## Alternatives considered

Replaying a prompt after a lost response can run a command twice. Prefer an
explicit failure and let the user inspect the folder before new work.

## Consequences

The node OS account and adapter are trusted, not sandboxed. The engine
stores guarded progress and exact pending requests, not adapter login data.
Stopping does not undo file changes. The activity UI is separate work.

## Open questions

None yet.
