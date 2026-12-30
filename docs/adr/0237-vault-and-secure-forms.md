# 0237 — Vault and secure forms

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 2, an unattended turn follows the same rules as the user's
  own.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): also in Discord and Slack, without a form.
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Owner direction: support Vault with the user's PC off, never sync or
  import from external providers, and let the AI request a secure form
  with no save option at all or offer saving by consent. The protocol,
  approval rules and limits below are draft choices.
- Proposed amendment: [0246](0246-vault-over-local-http.md) supersedes
  only the device transport restriction in item 1.
- Proposed amendment: [0258](0258-direct-secure-fill.md) adds direct
  fill alongside the form-bound POST in items 5–6.
- Proposed amendment: [0266](0266-typing-vault-values-on-a-nodes-desktop.md)
  amends items 2 and 5 for desktop typing only.
- Proposed amendment: [0292](0292-the-bot-enters-emails-and-names-itself.md)
  amends items 1 and 6: the bot enters what is no secret itself and can read
  such fields of an item for automatic use.
- Note (2026-12-29): proposed [0321](0321-enter-and-visible-usernames-in-the-secure-form.md)
  lets Enter go on in the form and shows usernames and emails while typing.
- Proposed amendment, 2026-12-30: [0334](0334-all-bots-for-the-vault.md) lets
  the bot grants of items 2 and 4 be "All", bots created later included.

## Context

An [ordinary question](0116-the-ai-asks-the-user-with-ask.md) gives the
answer to the model. A bot may need to sign in through its
[default browser](0079-browser-for-bots-on-a-node.md) without learning the
password, even when the user has no saved item.

## Decision

1. Keep `/ask` nonsecret. With `/secrets` the bot describes the fields and
   destination, not the values. A paired user in a private direct chat can
   submit once or cancel. Saving manual input requires both a request that
   permits it and explicit user consent. Otherwise omit the control and
   reject a save on the engine. Exclude fields marked as one-time codes.
   Keep pending decisions outside the event log. Require a paired device
   over HTTPS or loopback for Vault, separately from ordinary questions.
2. Use [workspace-local](0163-local-accounts-and-friends.md) templates,
   items, bot grants, exact HTTPS origins, optional expiry and per-item
   approval. An unattended submission, including a scheduled one, needs
   an explicit item revision, matching field IDs and site input names,
   automatic use on the item and Auto for the bot's
   [Computer use](0053-approval-settings-per-bot.md) category. Auto for
   the bot alone must not release a secret.
3. Offer one optional workspace passkey for approvals **in croffle**, not
   for pairing, encryption or authentication at the destination. Once
   enrolled, require user verification at the original croffle origin
   for interactive submissions, saving an automatic item, adding a bot
   to an existing provider and removing the passkey. Don't require the
   user to be present for each use of a standing automatic grant.
4. Protect local values, provider credentials and saved references with
   the [engine key](0078-one-engine-secret-key.md). External readers are
   off until configured by the operator on the engine or a trusted
   standalone node. Advertise only reader types and configuration fields.
   Require explicit references and grants on both the item and its
   provider. Resolve at use time, never list, sync, import or cache
   external entries. No fallback to a different reader or a local copy.
5. Amend [0079](0079-browser-for-bots-on-a-node.md) only for secure forms
   in the original workspace's default browser. Discover targets on a
   fresh snapshot and bind submission to that page and form. Use a fixed
   operation in an isolated world over the existing local Chromium
   debugging connection. Open no new port and expose no general script,
   reveal, clipboard or shell tool. Ordinary actions stay on agent-browser.
6. Send one top-level form by HTTPS POST to the same origin. Never follow
   redirects or show the response. Return a fixed outcome, not submitted
   values or provider output. Keep values out of tool events and activity.

## Alternatives considered

- A masked `/ask` field would still send answers to the model.
- A synchronized password store would retain data the user never selected.
- A desktop-only store would require the user's PC to be running.
- Passing values to agent-browser's `eval` would put them in a command
  and run in the page's JavaScript context.

## Consequences

A server-side reader can work with the user's computer off. A node
reader needs that node online. Trust the paired devices, engine, reader,
browser service and entire destination origin. This isn't end-to-end
encryption. The site receives the values, may reveal them on later pages
and may keep the browser signed in after a grant ends. A submission
doesn't prove sign-in; a timeout doesn't prove nothing was sent.
See [current status](../../CONTEXT.md#current-status),
[setup](../../README.md#vault-and-secure-forms) and
[security boundaries](../security.md#vault-and-secure-forms) separately.

## Open questions

None yet.
