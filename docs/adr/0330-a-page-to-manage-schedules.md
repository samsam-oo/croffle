# 0330 — A page to manage schedules

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): there is no
  page to manage schedules, which is inconvenient; propose how, with a first
  draft of the design.
- Owner feedback on the first draft, the same day (summarized): "New schedule"
  in particular must not be too complicated. Item 5 is the simpler form.
- Drafted by an agent and not approved individually: everything else below,
  above all the place in Settings, what a row and the details show, and how an
  edit is approved.
- **Only a draft on made-up data.** It is in the development preview at
  `/#design-preview-schedules` and in no production build. The app has no such
  page, address or button, and nothing of it is in the engine.
- Would amend, if accepted: [0044](0044-scheduled-reminders-and-prompts.md)
  item 11 and [0120](0120-cron-expressions-for-schedules.md), which leave out
  an app view.
- Related: [0329](0329-schedules-in-a-new-chat.md) (a new chat for each run).

## Context

A chat can have 64 schedules, but the only way to see them is to ask its bot.
Nobody can see all of them, or tell which one failed last night. Of the
engine's requests, `POST /api/schedules` lists and cancels the schedules of one
chat, and `POST /api/ai/dreams` creates one from a Dream idea
([documents.md](../documents.md#post-apischedules)).

## Decision

1. **Place.** A page "Schedules" in Settings, at `/settings/schedules`, after
   Vault. The phone's bottom bar keeps its four entries. Chat details shows the
   schedules of its chat, with a button to the page. Only group chats and shared
   rooms have Chat details today; see the open questions for direct chats.
2. **One list** over all bots and chats, soonest first, under Today, Tomorrow,
   This week and Later, with Paused at the end. A row has the bot's picture, the
   first line of the text, the next run, the rule in words such as "Weekdays at
   09:00", and the bot with its chat or "New chat each time". It says so when the
   last run failed or waits for approval. An expression shows as it is only
   where there are no words for it, and a time zone only where it is not the
   device's. The list can be narrowed to one bot. There is no search: the list
   is short, and sorted by what comes next.
3. **Details** in a dialog, on phones a sheet: the whole text, rule, time zone
   and next run; Run now, Pause or Resume, and Edit; where it runs; and recent
   runs as Done, Failed with its reason, or Waiting for approval, each of which
   opens its chat. Delete is in the menu and asks first, as for other things in
   Settings.
4. **Where it runs** is a choice between "Existing chat" and "New chat each
   time". A reminder has none, as it checks back on its own chat.
5. **A short form (owner feedback).** "New schedule" asks three things: what to
   do, when, and where it runs. The prompt has the focus.
   - "When" reads as one line, such as "Every day at 09:00". The choices are
     Every day, Weekdays, Every week and Once. A weekday or a date shows only
     for the last two.
   - The bot is chosen already, and changed from a small choice above the prompt.
     The chat is the bot's main chat, and can be changed only with "Existing
     chat" and more than one chat.
   - The time zone is the device's. It is quiet text, such as "Seoul time",
     that opens the list of zones when pressed.
   - No intervals, cron expressions or reminders here: ask the bot for them in
     chat. They are listed like all others. Editing one keeps its rule until
     another is chosen.
   - A problem shows at its field after "Create schedule" is pressed.

   Edit is the same form without the bot and the chat, which stay.

## What the page needs from the engine

| For | Today | Needed |
|---|---|---|
| The list | One chat at a time, 10 at a time | All chats of the account at once, with bot, chat and last outcome, and an event when one changes |
| Delete | `cancel` with the chat's ID | Nothing more |
| Pause, Resume, Run now | Nothing | A paused state that keeps the row, and one run outside the rule |
| Create and edit | Only the bot, or from a Dream idea | Both from a paired device, `new_chat` and the next run included |
| Runs in new chats | `croffle.sessions.schedule_id` of 0329 finds the chats of a repeating schedule while it exists | The outcome of each |
| Runs in the existing chat | Not recorded per schedule; only active schedules have a row | A record of runs with time, chat and outcome, and how long to keep it |

**Who may change a schedule.** As with cancel today, any active paired device
of the account, never a node. A guest bot or an automatic turn gets no new
rights.

**An edit needs a new approval.** An approval names the exact text and time, and
since 0329 where it runs. So Save, and the switch in the details, must store a
new one in the transaction that changes the row, with the device that pressed
it as requester and decider, as confirming a Dream idea does. The schedule then
runs with that device's authority and ends when that device is revoked. An edit
made meanwhile elsewhere is refused (`409`), not overwritten. Resume and Run now
change nothing that was approved, but must check that the approving device is
still active.

**Suggested order**

1. The list, Delete and opening the chat.
2. Pause, Run now, Edit and New schedule.
3. Recent runs, and with them "Last run failed" in the list.

Each step is useful alone, and what a step lacks is left out rather than shown
as disabled.

## Alternatives considered

- **A fifth entry in the phone's bar, or an entry in the rail.** Not chosen:
  schedules are looked at now and then, unlike chats and the Inbox.
- **A tab in each bot's settings.** Not chosen as the only place: what runs next
  would be spread over all bots.
- **Only in Chat details.** Not chosen: one has to know the chat first.
- **A calendar.** Not chosen: a schedule every 30 minutes fills it, and it does
  not fit a phone.
- **Everything in the form,** with intervals, "Advanced (cron)", the time zone
  and the next run in words. This was the first draft. The owner found it too
  complicated.
- **"Custom" with a cron expression at the end of the rules.** Left out: it asks
  for a syntax that the bot can write for the user.
- **Undo instead of asking before Delete.** Not chosen: Settings asks everywhere
  else.

## Consequences

- Nothing changes for users yet.
- The page would show the texts of all schedules of an account to each of its
  paired devices. They can read the same in the chats today.
- Standing work could be created without the AI. The press of the button is then
  its approval, also with "Schedules" on Manual.
- The draft works out next runs by itself, and only for common expressions. In
  the app the engine has to give them.
- **Not verified:** real phones, the software keyboard over the form, other
  browsers, and people using it. The draft was looked at in headless Chromium.

## Open questions

- Whether this ADR is accepted, and the place in Settings with it
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Where a direct chat shows its schedules. Its header opens the bot's profile,
  which could list the schedules of that bot.
- Whether an edit from another device should move the schedule to that device, as
  drafted, or keep the approving device.
- How long to keep recent runs, and whether a schedule that ran once stays in
  the list for a while.
- Whether Run now moves the next run, and whether it is allowed while paused, as
  drafted.
