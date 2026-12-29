# 0330 — A page to manage schedules

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): there is no
  page to manage schedules, which is inconvenient; propose how, with a first
  draft of the design.
- Owner feedback on the first draft, the same day (summarized): "New schedule"
  in particular must not be too complicated. Item 5 is the simpler form.
- Owner, the same day, on seeing the simpler draft: go on with it. This is the
  go-ahead to build it, not an acceptance of each detail below.
- Drafted by an agent and not approved individually: everything else below,
  above all the place in Settings, what a row and the details show, that an edit
  belongs to the device that saves it, and how many runs are kept.
- Amends, in part (their texts are not changed):
  - [0044](0044-scheduled-reminders-and-prompts.md) item 11 and
    [0120](0120-cron-expressions-for-schedules.md), which leave out an app view;
  - [0329](0329-schedules-in-a-new-chat.md): a schedule can now be switched
    between its chat and a new chat for each run.
- Unchanged: what the bot can do with `/schedule`, delivery, and the limits.

## Context

A chat can have 64 schedules, but the only way to see them was to ask its bot.
Nobody could see all of them, or tell which one failed last night. The engine
listed and cancelled the schedules of one chat at a time, and kept nothing about
a run.

## Decision

### The page

1. **Place.** "Schedules" in Settings after Vault, at `/settings/schedules`. An
   open schedule, its form, and the list of one bot have addresses of their own.
   The phone's bottom bar keeps its four entries. Chat details of a group lists
   the schedules of its chat, and the profile of a bot, which the header of a
   direct chat opens, leads to the page with that bot chosen.
2. **One list** over all bots and chats, soonest first, under Today, Tomorrow,
   This week and Later, with Paused at the end. A row has the bot's picture, the
   first line of the text, the next run, the rule in words such as "Weekdays at
   09:00", and the bot with its chat or "New chat each time". It says so when the
   last run failed or waits for approval. An expression shows as it is only
   where there are no words for it, and a time zone only where it is not the
   device's. The list can be narrowed to one bot. There is no search: the list
   is short, and sorted by what comes next.
3. **Details** in a dialog, on phones a sheet: the whole text, rule, time zone
   and next run; Run now, Pause or Resume, and Edit; where it runs, with a
   button that opens the chat; and recent runs, each of which opens its chat at
   its first message. Delete is in the menu and asks first, as for other things
   in Settings.
4. **Where it runs** is a choice between "Existing chat" and "New chat each
   time". A reminder has none, as it checks back on its own chat.
5. **A short form (owner feedback).** "New schedule" asks three things: what to
   do, when, and where it runs. The prompt has the focus.
   - "When" reads as one line, such as "Every day at 09:00". The choices are
     Every day, Weekdays, Every week and Once. A weekday or a date shows only
     for the last two.
   - The bot is chosen already, and changed from a small choice above the prompt.
     The chat is the bot's main chat. Another of the bot's chats in the list can
     be chosen, or a group it is in.
   - The time zone is the device's. It is quiet text, such as "Seoul time",
     that opens the list of zones when pressed.
   - No intervals, cron expressions or reminders here: ask the bot for them in
     chat. They are listed like all others. Editing one keeps its rule until
     another is chosen.
   - A problem shows at its field after "Create schedule" is pressed.

   Edit is the same form without the bot and the chat, which stay.
6. **Schedules made in Discord or Slack** are listed with the platform and the
   name of the connection. The app does not show what is said there, so neither
   the conversation nor a run opens, and "Runs in" is no choice. Results are not
   posted there by themselves, as before
   ([channels.md](../channels.md)).
7. **Up to date.** The page reads the list again on every `schedules_changed`,
   after a reconnect, and every 15 seconds while it is in sight. The end of a run
   has no event for it, so it can show up to 15 seconds late.

### The engine

The contract is in [documents.md](../documents.md#get-apischedules).

8. **Requests.** `GET /api/schedules` gives any active paired device every
   schedule of the account. `POST /api/schedules` has the new operations
   `create`, `update`, `pause`, `resume`, `run`, `cancel` without a chat, and
   `runs`. A node has no access, and a bot gets no new rights. The engine works
   out every due time, never the app.
9. **An edit needs a new approval.** An approval names the exact text, time and
   place. So `create` and `update` store a new one in the transaction that
   changes the row, with the device that pressed the button as requester and
   decider. The schedule then runs with that device's authority and ends when
   that device is revoked. `update` names the revision it was made from; after
   an edit elsewhere it is refused (`409`), not merged or overwritten. The app
   then keeps what was entered. What an edit leaves out stays, so a new text
   does not move the next run.
10. **Pause** keeps the row, which is then never due. Resuming takes the first
    occurrence after now. A one-time schedule whose time has passed can't be
    resumed (`409`): edit it or run it now.
11. **Run now** asks for one more run and changes neither the rule nor the next
    run, also for a one-time schedule and while paused. Asking again before it
    started changes nothing. It waits for the last run like any other.
12. **Runs.** The start of each run is recorded with its time, chat, first event
    and whether it was asked for, but no text (migration `0144`). The newest 20
    of a schedule are kept and are deleted with it. How a run ended is read from
    the events of its turn.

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
- **Keeping the first approving device after an edit.** Not chosen: that device
  never saw the new text.
- **An event for the end of a run.** Not chosen: every turn would have to know
  about schedules, for a list that is looked at now and then.

## Consequences

- The page shows the texts of all schedules of an account to each of its paired
  devices. They could read the same in the chats before.
- Standing work can be created without the AI. The press of the button is its
  approval, also with "Schedules" on Manual.
- A one-time schedule is deleted when it has run, and its run with it. The chat
  is then the only trace.
- Runs from before migration `0144` are not listed.
- With an older engine the page says that it could not load the schedules.
- **Not verified:** a real AI CLI, real Discord or Slack, real phones, the
  software keyboard over the form, other browsers, and people using it. The page
  was looked at in headless Chromium on made-up data.

## Open questions

- Whether this ADR is accepted, and the place in Settings with it
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- Whether an edit from another device should move the schedule to that device, as
  built, or keep the approving device.
- Whether 20 runs are the right number, and whether a schedule that ran once
  should stay in the list for a while.
