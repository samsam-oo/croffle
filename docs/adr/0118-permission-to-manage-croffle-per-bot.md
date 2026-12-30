# 0118 — Managing croffle is a permission of each bot

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 4, the permission counts in every turn, whatever started it.
- Default in items 2–3 superseded by [0252](0252-bot-access-defaults.md)
  (proposed): on without a saved permission.
- Item 1 amended by [0274](0274-read-the-bot-list-without-a-card.md)
  (proposed): for `bots` the permission alone is enough.
- Item 1 amended by [0331](0331-lookups-without-a-card.md) (proposed): the
  same for every pure lookup.
- Item 1 amended by [0235](0235-use-assigned-app-accounts-by-id.md)
  (proposed): the permission is still required, but MCP setup Auto also
  covers integration settings lookup and app account renaming.
- Date: 2026-12-22
- Deciders: project owner
- Owner direction, 2026-12-22 (summarized from Korean): using `/manage`
  should probably become a permission setting, since it does not seem right
  that just anyone can do it.
- Drafted for this change and not approved by the owner: everything else
  below. That includes setting it per bot, off by default for existing bots
  too, one switch for all of `/manage`, which turns count, what happens to
  waiting requests, that every paired device may change it, that the AI
  cannot, the route, and the labels.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0104](0104-the-ai-manages-croffle-itself.md) item 1 (only a bot with
    the permission carries things out), item 3 (the permission is checked
    before the approval), item 4 (giving the permission stays with a
    person), and item 10 (who can cause a request, now enforced);
  - [0098](0098-connected-apps-chat-with-the-bot.md) item 1, only that a
    connected app gets everything a direct chat has: `/manage` is left out;
  - [0053](0053-approval-settings-per-bot.md) item 7, only that a bot's
    page has one more section.
- Unchanged: the approval of every request, reads included and also in Auto,
  the operations, how secrets are entered, the guide, which any bot can
  read, and all other actions of a bot.
- Amended in part by:
  [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md)
  (proposed): some MCP requests need no approval with "MCP setup" on Auto, and
  for two MCP requests the permission also counts in answers to people in
  Discord and Slack (item 4). The text below is unchanged.

## Context

[0104](0104-the-ai-manages-croffle-itself.md) let every bot ask to change
croffle itself. The approval of each request was the only limit. It answers
"may this happen now?", not "should this bot be asking at all?". A bot made
for one Discord channel or for an outside app could put a card on the user's
screen as well as the bot the user trusts with the setup, and each card is
another chance to approve something by mistake.

0104 also left it to guidance that a bot does not use `/manage` in automatic
turns, and let a connected app lead its bot to ask.

## Decision

1. **A permission apart from the approval (owner-directed).** Two things are
   needed: the bot has the permission, and a person approves the request.
   Neither replaces the other. The permission approves nothing, and no
   approval gives the permission.

2. **Per bot, off by default.** The switch "Manage croffle" is under
   Settings → Bot settings → the bot → "Permissions". It is off for every
   bot, existing and new, until someone turns it on, whatever the bot's
   approval settings and `CROFFLE_APPROVAL_MODE` say. It covers all of
   `/manage`, reads and `local` included.

3. **Only a person at a paired device changes it.** Any active paired device
   may, as with every other setting; croffle has one user and no owner role
   among devices. `/manage` has no operation that reads or changes it, so a
   bot can give it neither to itself nor to another bot, not even with an
   approval. A bot created through `/manage` starts without it.

4. **Only for the user's own messages in the app.** The permission counts
   in a turn that answers a message the user sent in the app, in a direct or
   a group chat. In a group the bot that makes the request needs it itself;
   the lead's does not count for others. A member that the lead brings in
   ([0085](0085-lead-answers-and-may-bring-in-others.md)) still answers the
   user's message, so it may ask if it has the permission itself. Refused
   also with the permission are replies to a connected app, messages and
   tasks from another bot through `/bots` and reports on them, schedules,
   check-backs, and answers to people or webhooks in channels.

5. **Checked by the engine.** A request without the permission, or from such
   a turn, is `forbidden` at once and creates no approval.

6. **Turning it off ends what waits.** Requests of that bot still waiting for
   an approval are denied in the same step and can be neither opened nor
   approved any more, also if the permission is turned on again at once. The
   bot has to ask anew. So whatever still waits belongs to a bot that has the
   permission. A request that was already approved runs to its end, and
   nothing already done is undone.

7. **Route and storage.** `GET /api/ai/permissions` →
   `{"bots":[{"bot_id":1,"permissions":{"manage":false}}]}`, every bot in ID
   order. `POST /api/ai/permissions`
   `{"bot_id":1,"permissions":{"manage":true}}` → `{"ok":true}`. Both need
   the key of an active device. The value is the setting
   `bot.<id>.permissions`; a change is a `settings_changed` event with that
   key, without the value.

## Alternatives considered

- **Only the approval, as in 0104.** Not chosen: the owner wants to decide
  who may ask at all.
- **An eighth approval category.** Not chosen: a category chooses between
  Auto and Manual. It has no "never", and Auto must not apply here.
- **One switch for all bots.** Not chosen: it would open `/manage` to the
  channel bot together with the bot that is meant to do the setup.
- **On for existing bots.** Not chosen: nobody has decided that for them.
- **A permission per operation or area.** Not chosen for now: every request
  is shown and approved one by one already.
- **An owner device that alone may give it.** Not chosen: devices have no
  roles, and this would be a change of its own.
- **Letting a bot ask for the permission with an approval.** Not chosen: the
  one tap this is meant to be separate from would then be enough.

## Consequences

- After the upgrade no bot can manage croffle until the user turns it on.
  "Register this MCP server" then gets the answer that this bot lacks the
  permission and where it is.
- A scheduled prompt, a delegated task, or a connected app can no longer
  lead to a `/manage` request.
- **The permission is not a guard against text from outside.** In a turn that
  counts, a web page can still talk a permitted bot into a request. Reading
  the card stays the protection.
- **It limits `/manage`, not everything a bot can reach.** A bot that may
  operate a screen or browser where croffle is open and paired could press
  the switch, or an approval, like a person there.
- Any paired device, a stolen one included, can turn it on until it is
  revoked.
- Not verified: no real AI CLI was used with it.

## Open questions

- Whether this ADR, with its drafted details, is accepted, above all off by
  default for bots that already exist.
- Whether single areas, such as only the chat list or only the look of the
  app, need a permission of their own.
- Whether changing the permission should be kept to certain devices.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
