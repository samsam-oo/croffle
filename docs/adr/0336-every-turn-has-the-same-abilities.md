# 0336 — Every turn has the same abilities

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending review)
- Owner directions in chat, 2026-12-30 (translated from Korean):
  - "Unlock everything. The assumption is that only trusted places are
    processed."
  - "Changing croffle settings: if it is auto, just let it happen."
- Decided by the owner: item 1 for every source listed there, item 2, and that
  the user's approvals and switches stay what they are (item 3).
- Drafted, not approved individually: the limits of 4 steps and 24 items, the
  hourly caps, how long a card waits and where it shows (item 4 and 5), the
  name of the approval category, how policies stored before it are read, and
  what is left out as impossible (item 6).
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part (their texts are not changed beyond a note):
  - schedules and work between bots:
    [0044](0044-scheduled-reminders-and-prompts.md) item 6,
    [0045](0045-check-back-reminders-and-work-between-bots.md) item 7,
    [0278](0278-notices-between-chats.md),
    [0286](0286-cancel-reminders-of-finished-work.md) item 4,
    [0303](0303-background-commands.md) item 8,
    [0304](0304-resumed-and-nested-delegation.md) item 3 and
    [0329](0329-schedules-in-a-new-chat.md) item 8;
  - groups and guests: [0085](0085-lead-answers-and-may-bring-in-others.md),
    [0288](0288-mention-any-of-your-bots-in-any-chat.md) items 5 and 8 and
    [0290](0290-group-chats-with-every-permission.md) item 4;
  - questions: [0116](0116-the-ai-asks-the-user-with-ask.md) items 6 and 7,
    [0178](0178-question-cards-and-remembered-preferences.md) and
    [0272](0272-masked-secrets-and-one-time-codes-in-chat.md);
  - managing croffle: [0104](0104-the-ai-manages-croffle-itself.md) items 3 and
    10, [0118](0118-permission-to-manage-croffle-per-bot.md) item 4,
    [0140](0140-mcp-approvals-setup-from-channels-and-approval-alerts.md),
    [0241](0241-approval-mode-for-all-nine-categories.md) and
    [0252](0252-bot-access-defaults.md);
  - Vault and browser: [0237](0237-vault-and-secure-forms.md) item 2,
    [0238](0238-vault-lock-and-browser-approvals.md) item 3,
    [0248](0248-automatic-secure-login.md),
    [0265](0265-ask-for-the-account-first.md),
    [0266](0266-typing-vault-values-on-a-nodes-desktop.md),
    [0269](0269-one-call-sign-in-and-no-automation-flag.md) item 5,
    [0270](0270-one-approval-per-sign-in-and-cached-login-names.md) and
    [0292](0292-the-bot-enters-emails-and-names-itself.md);
  - context: [0090](0090-capture-consolidation-and-skill-learning.md) item 10,
    [0191](0191-context-compaction-in-direct-chats.md) item 1,
    [0199](0199-provider-web-search.md) item 1,
    [0113](0113-images-in-chat-in-both-directions.md) and
    [0263](0263-recall-notes-and-other-chats.md) item 1;
  - channels: [0076](0076-channel-connections-owned-by-one-bot.md),
    [0089](0089-change-the-answering-bot-and-opt-in-memory-in-channels.md),
    [0115](0115-read-older-discord-and-slack-messages.md),
    [0129](0129-open-memory-and-full-context-by-default.md),
    [0151](0151-built-in-guides-for-discord-and-slack-answers.md) and
    [0279](0279-channel-messages-with-the-apps-permissions.md) item 6;
  - connected apps: [0098](0098-connected-apps-chat-with-the-bot.md);
  - people: [0159](0159-independent-accounts.md) item 5,
    [0163](0163-local-accounts-and-friends.md),
    [0167](0167-friends-and-asking-a-shared-bot.md) item 3,
    [0190](0190-several-people-and-bots-in-one-chat.md),
    [0193](0193-ask-a-friends-bot-one-to-one.md) and
    [0196](0196-ask-several-of-a-friends-bots.md).

## Context

A bot could do less when its turn was not started by the owner's message. The
limits had grown with each feature and differed: a scheduled turn could use the
signed-in browser but not hand on work, a check-back could send a notice but not
look into another chat, a webhook had no tools at all. Work the owner had asked
for stopped halfway, in turns where nobody could be asked. The guidance repeated
these bans, so that bots declined things the engine allowed.

Most of the limits guarded against a stranger or an injected text using the
owner's reach. The owner decides who and what reaches a bot, and takes that
decision as the boundary.

Two kinds of protection did not depend on who started a turn: the approvals and
switches the user sets, and limits on cost. The first stay. The second have to
grow, because turns that may start turns can go on forever.

The provider's prompt cache is a reason of its own. A list of tools or a system
prompt that depends on what started a turn breaks the cache of the chat
([0335](0335-same-tools-and-prompt-for-every-run-of-a-session.md)).

## Decision

1. **One set of abilities.** Every turn of a bot has the tools, permissions and
   approvals of the owner's message in a private direct chat, whatever started
   it: a schedule, a check-back, a message, job or report between bots, a notice,
   the end of a background command, a person or another bot on Discord or Slack,
   a webhook, a connected app allowed to chat, a friend or shared room, and a
   mention as a guest. The guidance no longer tells the bot to hold back for the
   source. The prompt, note or brief of a turn counts as the user's request. Text
   it quotes or that the bot reads is data, as before.
2. **Settings of croffle follow the mode.** A tenth approval category, "Croffle
   settings" (`manage`), covers every change with `/manage`. On Auto a change
   runs at once for the device of the turn, and the chat and the approval record
   say what was changed. On Manual the card stays. A card always comes where the
   user has to take part: typing a password, key or token, signing in, receiving
   a link, code or pairing token, or an action of the open page.
   - Without a saved policy it is Auto, like every category.
   - A policy saved before it existed reads as Auto only if every category saved
     in it is Auto, else as Manual.
   - "MCP setup" stays. With either of the two on Auto its requests run.
   - The permission "Manage croffle" is still needed and cannot be changed by a
     bot.
3. **What the user sets still decides:** approvals, the question to a friend's bot
   that always asks, "Manage croffle", access lists and "Use app tools" of a
   connection, "Memory and profile", the recall switch, Vault items, grants and
   lock, nodes and assignments, and Computer use. Passwords, keys and tokens are
   never asked for in chat or stored.
4. **Limits on what goes on by itself.**
   - *Chains.* Each automatic turn has a depth and a root (migration `0145`): the
     turn of a person, or each run of a repeating schedule. At depth 4 a turn
     starts nothing more, and all automatic turns of one root start at most 24
     schedules, bot jobs, waking notices and background commands together. Beyond
     it is `limited`, before anyone is asked. The end of a background command keeps
     the depth of the turn that started it, and one may start at any depth, so that
     build, test and deploy can follow each other. Commands therefore count toward
     the 24, or a command and the turn at its end could repeat for good. Automatic turns of one bot keep at most 64 active
     schedules over all chats.
   - *Outside loops.* Two services can trigger each other through a channel or
     webhook, where no chain shows. So a connection starts at most 60 turns an
     hour for bots and webhooks, and a room 60 for friends. Each is a root of
     depth 1.
   - The older limits stay: 4 automatic turns at once, the end after a command
     failed the same way 20 times
     ([0313](0313-repeated-command-failures-in-unattended-turns.md)), now also in
     the turns of bots, webhooks and friends, the 200 calls of a turn, and the
     limits of delegation, notices and schedules.
5. **Asking from every turn.** `/ask` waits like an approval, until the turn ends,
   at most an hour. From a channel, a webhook or a friend's turn the card shows in
   the app under "Channel approvals", without the conversation. The people there
   are asked in the reply. The bot is told to ask in a turn nobody watches only if
   it cannot go on without the answer.
6. **Not possible, and why.**
   - A secure form in the turn of a channel, a webhook or a friend: the app shows
     no chat for it. A login that needs no form works.
   - A guest cannot create or upgrade a schedule: that belongs to a bot of the
     chat.
   - A group has no notes of its own (`/thread`), also for the owner.
   - A webhook has no place where its answer, or a picture, could be posted. The
     bot sends what should be seen itself.

## Alternatives considered

- **Unlock only the owner's own automatic turns.** Proposed first, with channels,
  apps, friends and webhooks left as they were. The owner chose everything.
- **A switch per source.** Not chosen: the access lists, permissions and approvals
  already say who and what a bot trusts, and the owner asked for one assumption.
- **A card for the serious changes of croffle even on Auto,** such as deleting a
  bot or opening approvals. Not chosen: the owner asked that it just happens.
- **No limit on chains, or one that ends repeating schedules too.** The first can
  run away without anyone noticing, the second would stop a daily report after a
  while.

## Consequences

- **Anyone let in on a channel, a connected app, a friend or a webhook acts with
  the owner's reach.** On Auto, the default, nobody is asked. That covers commands
  on nodes, websites the bot is signed in to, sign-ins with Vault items on Auto,
  app accounts, other channels, a search in the owner's other private chats, work
  for other bots, and changes to croffle's settings.
- **Prompt injection reaches as far.** An issue title in a webhook, a mail, a web
  page or a customer's message can steer a turn that has all of this, often with
  nobody watching. That such text is data is guidance to a model, not a barrier.
- **With "Croffle settings" on Auto the bot can loosen the other categories.**
  Manual for commands holds only while this one is on Manual too, or "Manage
  croffle" is off.
- **An upgrade widens existing installations without a question.** Bots whose saved
  categories are all Auto, or that have none saved, change croffle without a card.
  Existing webhooks, bots a connection answers, connected apps allowed to chat and
  shared bots get tools.
- **Private words can travel.** Recall runs in the turns of a connected app and of
  other bots' work, and chat notes can be read by every turn of the chat. An answer
  can carry them out.
- To narrow it: list people under **Access**, turn app tools off, set "Approval
  mode" to Manual, or "Croffle settings" and "Computer use" alone, turn "Manage
  croffle" or recall off, set Vault items to ask, take away nodes and accounts,
  stop sharing a bot, or give what strangers reach a bot of its own with few
  grants. The list is in
  [security.md](../security.md#everyone-you-let-in-acts-as-you).
- A question or an approval that nobody answers holds its chat, and one of the four
  places for automatic turns, for up to an hour.
- More turns run with tools, so they take longer and cost more, a friend's question
  included.
- Automatic turns now continue the same AI conversation after a compaction, and the
  prompt cache holds across what started a turn.
- Not verified: real AI CLIs, Discord, Slack, webhook senders, connected apps and
  engines of friends, and how real models behave with these texts.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether 4 steps, 24 items and 60 turns an hour fit real use.
- Whether results of schedules, bot work and commands started from a channel should
  be posted there.
- Whether some changes of croffle, such as opening approvals or removing devices,
  should ask even on Auto.
