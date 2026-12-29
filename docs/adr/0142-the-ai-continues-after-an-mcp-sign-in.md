# 0142 — The AI continues by itself after an MCP sign-in

- Status: proposed
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): item 3, no `invalid` for Discord and Slack alone.
- Date: 2026-12-24
- Deciders: project owner
- User direction, 2026-12-24 (summarized from Korean): when a sign-in to an
  MCP server succeeds, the AI should be told, so that it can continue by
  itself.
- Drafted for this change and not approved by the owner: everything else
  below, namely that the request itself waits, what it answers, the time
  limit, and what the AI does after a failure.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0104](0104-the-ai-manages-croffle-itself.md) items 5 and 7, only for
    `change_mcp_oauth` `start`: the AI learns the outcome of the sign-in
    instead of the name of what was shown, and success means signed in, not
    started;
  - [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
    item 5: the bot, and so the channel, learns whether the sign-in
    succeeded, not only that a link was shown. It still never gets the link.
- Unchanged: the card and the tap that starts a sign-in
  ([0134](0134-mcp-sign-in-from-the-app-window.md)), the flow and its checks
  ([0068](0068-oauth-sign-in-for-mcp-servers.md)), what the approving device
  gets, sign-ins of AI accounts, and connecting accounts at Composio.

## Context

A bot could ask for a sign-in to an MCP server, but its request ended as soon
as the provider's page was ready. The bot then told the user to finish there
and to write again. The actual task stood still until they did, although the
engine knew at once that the sign-in was done.

Forces: a reply that was stopped must not start again by itself. The AI must
not get a link, a code, or a token. Whoever approves needs the provider's page
immediately, not after the sign-in.

## Decision

1. **The request waits.** A `/manage` request `change_mcp_oauth` with `op`
   `start` stays open after its approval until the sign-in has an outcome.
   The turn that asked then goes on with the original task. There is no new
   chat message, prompt, or turn, and nothing already done is run again. This
   holds in the app and in answers on Discord and Slack.

2. **The approving device does not wait.** `POST /api/manage` answers it as
   before, with the link and the cookie of the flow, as soon as the flow has
   started.

3. **Only this sign-in counts.** The outcome comes from the one flow that the
   approval started, not from the status of the server.

   | The AI gets | When |
   |---|---|
   | `{"status":"connected"}`, nothing else | the sign-in is saved |
   | `unavailable` | the provider refused, the exchange failed, or time ran out |
   | `conflict` | it was cancelled or disconnected, another sign-in replaced it, or the server was removed |
   | `unauthorized` | the device of the turn or the approving device was revoked |
   | `invalid` | only from Discord and Slack: the bot lost the server meanwhile |

   The user has 10 minutes to come back from the provider. An answer accepted
   by then may take up to 60 seconds more until the sign-in is saved, so the
   request waits at most 665 seconds, with 5 to spare. An unanswered sign-in
   can therefore end as `unavailable` only after about 11 minutes. A denied
   card is `forbidden`, and a sign-in that could not
   start has the fault it had before. The log gets the one outcome, `ok` or a
   fault code, when the waiting ends, not when the link is shown. The AI and
   the logs get no address, code, token, account, or text of the provider.

4. **A stopped reply stays stopped.** Stop, the end of the turn, or a restart
   of the engine ends the waiting. After Stop the user can still finish the
   sign-in on the device; it is then saved, but wakes no bot, and the log
   holds no outcome of the request. A restart also ends the sign-in itself.

5. **What the AI does next (guidance).** After `connected` it continues at
   once with the server's tools and the task, without asking the user to
   report back. It does not blindly repeat an earlier call that may have
   changed something. After a failure it says so and starts no other sign-in
   unless the user asks.

6. **Settings stay as they are.** A sign-in started in Settings tells no bot,
   since no request waits for it.

## Alternatives considered

- **A message or an automatic turn after the sign-in.** Not chosen: it would
  put words in the user's name or start a bot that was stopped, and the task
  would have to be reconstructed.
- **The AI asking for the status again and again.** Not chosen: on Manual each
  read needs an approval, and it costs model calls.
- **Keeping the approving request open.** Not chosen: the device needs its
  answer to open the provider's page.
- **Waiting for the server's status to become `connected`.** Not chosen: it
  can already be so from an earlier sign-in, or become so through another one.

## Consequences

- One tap and the consent at the provider are enough; nobody has to write
  "done".
- The reply runs while the user signs in, for about 11 minutes at most.
  In Discord and Slack the answer comes only then.
- If the provider's page does not open and the user starts again in Settings,
  the waiting request ends as `conflict`. The user then has to ask the bot
  again.
- No migration, no new route, and no change in the apps.
- Not verified: a real AI CLI, provider, MCP server, Discord, or Slack.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether connecting an account at Composio should continue in the same way.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
