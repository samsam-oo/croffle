# 0116 — The AI asks the user with `/ask`

- Status: proposed
- Extended by proposed
  [0435](0435-images-in-question-cards-and-photo-answers.md): owner-approved
  H option A for question pictures, several galleries and a separate photo
  answer type. Backend fields, retained photos, retries and compatibility
  are drafted there; that scope adds no UI. Historical text below is unchanged.
- Extended by proposed
  [0413](0413-strict-recall-and-explicit-context-provenance.md), item 37:
  the built-in ask guide requires self-contained cards, because a card can
  hide preceding prose or tables. No card UI or request limit is changed.
- Amended in part by [0377](0377-mentions-anywhere-and-multiline-answers.md)
  (proposed, owner-directed 2026-12-31): text and free "other" answers accept
  multiple lines in growing fields; every in-app free-input question card,
  including Inbox, uses Enter/Shift+Enter for newlines and the send arrow for
  submission. OS notification quick replies stay unchanged. Existing limits
  and answer/default validation still apply. Historical text below is unchanged.
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 7, cards in every turn, and item 6, a card waits until its
  turn ends.
- Amended in part by [0178](0178-question-cards-and-remembered-preferences.md)
  (proposed): how to ask and who chooses which answers to remember.
- Amended in part by [0271](0271-a-message-closes-a-waiting-question.md)
  (proposed), only item 6: a message sent meanwhile closes the card. It is
  still never an answer.
- Date: 2026-12-22
- Deciders: project owner
- Amended in part by [0272](0272-masked-secrets-and-one-time-codes-in-chat.md)
  (proposed), only item 2: a card may ask for a one-time code.
- Agreed by the user on 2026-12-22 as a design (summarized from Korean),
  after a written proposal:
  - an `/ask` action of croffle's own, the same for Codex and Claude Code,
    that shows a card and lets the same task go on with the answer;
  - the 17 input types and six presentations of items 3 and 4, and the
    common fields of a question;
  - "decide for me" kept apart from skipping, and an outcome for the whole
    request apart from the state of each answer;
  - asking kept apart from approval, and no secrets in it;
  - how a waiting question behaves with new messages, several devices, Stop,
    reconnecting, restarts, automatic runs, Slack and Discord, and time
    running out;
  - a notification, a badge in the chat list, inline cards that fold after
    the answer, group chats, choices about the current screen, and
    remembering an answer only when the user chooses to;
  - three modes per bot, with Balanced as the default.
- Drafted for this change and not approved one by one: names of routes,
  events, and fields where the proposal had none, every number (counts,
  sizes, the 15 minutes), what is stored, what a file or a location can be,
  the way answers are remembered, the notification's `kind`, and wording.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part:
  - [0107](0107-phone-notifications-without-an-account.md) items 2, 5, 6,
    and 9: a second notification, `answer_needed`;
  - [0065](0065-steering-a-running-reply.md) and
    [0037](0037-send-during-a-reply-and-paged-history.md): their rules also
    hold while a reply waits for an answer;
  - [0104](0104-the-ai-manages-croffle-itself.md) item 4: answering stays
    with a person, and so does the mode of item 10 for now.
- Unchanged: approvals and their settings
  ([0046](0046-automatic-approval-by-default.md),
  [0053](0053-approval-settings-per-bot.md)), questions between group
  members ([0054](0054-one-visible-question-between-group-members.md)), and
  automatic learning
  ([0109](0109-automatic-learning-on-by-default-and-set-per-bot.md)).
- The texts of these ADRs are not rewritten beyond a note.
- Note (2026-12-23): the proposed
  [0127](0127-notifications-on-mac-iphone-and-web.md) extends item 11 to Mac
  and browsers. Only Apple push uses the gateway and skips a device that
  acknowledged the event.
- Note (2026-12-23): the proposed
  [0130](0130-notification-previews-and-opening-the-chat.md) supersedes
  item 11 only for fixed text and payload: an alert can show the first
  question and open the chat, without revealing either to the gateway.
- Note (2026-12-24): the proposed [0139](0139-notification-quick-actions.md)
  amends item 11: some single questions can be answered from a Mac alert or
  a notice in an HTTP tab. Item 2 and the rest of item 6 stay as they are.
- Extended by [0302](0302-parallel-tool-calls.md) (proposed): not only a
  waiting card but other calls of a reply too can run beside each other.

## Context

A bot that lacked a decision could only write a question and end its turn.
The answer then arrived as a new message, the choices were prose, and work
that did not depend on the answer stopped too. The only cards were
approvals, which allow an action and say nothing about what the user wants.

Forces:

- An answer is a fact about the user's wishes. If silence, a timeout, or a
  preselected value counted as one, the bot would act on something nobody
  said.
- Approvals are automatic by default (0046). An answer that also counted as
  consent, or the reverse, would blur the one line that protects actions.
- What reaches the model can come from a web page or a file, so a question
  can be the page's idea and not the bot's.
- Several devices show the same chat, and nobody watches a scheduled run.
- The event log is append-only and reaches every device.

## Decision

1. **One action for the AI (agreed).** `/ask <JSON>` is an action of the
   `croffle` tool. It is not a slash command: typed in the app it is
   ordinary text. The call waits, and its result goes to exactly the bot and
   turn that asked, in a direct or a group chat. No new turn starts.

2. **Asking is not approving (agreed).** An answer is data. It allows no
   action, answers no approval card, and is never run as a command; what
   needs an approval still asks. Auto approvals do not answer questions, and
   an approval cannot be delegated to the AI. Passwords, tokens, keys, and
   sign-in codes are never asked for; `/manage` has its own fields for them.
   The secret guard checks prompts and answers and refuses what looks like a
   credential, which is a check of form and no guarantee.

3. **Request.** `title`, `questions` (1 to 12), and optionally
   `description`, `presentation`, and `timeout_seconds`.

   | `presentation` | For |
   |---|---|
   | `quick_reply` | One simple choice, answered with one tap |
   | `choice_card` | A choice whose options need a description |
   | `form` (default) | Several questions at once |
   | `comparison` | Options side by side, by the rows in `details` |
   | `review` | Going through a list and ticking entries |
   | `wizard` | One question after another, depending on earlier answers |

   A question has `id`, `type`, `title`, and optionally `description`,
   `reason`, `required` (true unless given), `options`, `recommended` with
   `recommendation_reason`, `default`, `placeholder`, `allow_other`,
   `allow_delegate`, `allow_skip`, `validation`, `unit`, `visible_when`,
   `entity`, and `screen`. The full reference is in
   [documents.md](../documents.md#agent-tool-ask).

   A recommendation or a `default` is only shown or filled in. It becomes an
   answer when the user sends it. A question that is not required may be
   skipped. Options have at most 30 entries; 2 to 5 are advised.

4. **Types.** `single_select`, `multi_select`, `boolean`, `text`,
   `textarea`, `number`, `date`, `time`, `datetime`, `date_range`, `slider`,
   `ranking`, `image_select`, `file`, `color`, `location`, and
   `entity_select`. Limits drafted here:
   - `image_select` refers to images of the bot's latest gallery in that chat
     ([0113](0113-images-in-chat-in-both-directions.md)) by index; the
     engine checks them. There is no field for an address or HTML.
   - `entity_select` lists the real bots or nodes. The engine fills them in,
     and the AI cannot supply its own.
   - `file` is the text of one file the user picks, at most 16 KiB of UTF-8.
     Text and CSV go as they are. An Excel `.xlsx` of at most 2 MiB (8 MiB
     unpacked) becomes CSV in the page, without hidden sheets but with hidden
     rows and columns, and the workbook is not uploaded. The user can read the
     exact text before sending it. Old `.xls` files, workbooks with a password,
     PDFs, and images are not possible.
   - `location` is a place or address the user types. The device's position
     is not read.
   - `screen` on a `single_select` shows the newest live screenshot of the
     bot beside labelled choices, if the page still has one. The picture is
     not stored with the question
     ([0086](0086-continue-work-in-the-same-window-and-tab.md) item 10).
   - `datetime` is local time without a time zone.

5. **Result.** The whole request ends as `answered`, `cancelled`, `expired`,
   or `interrupted`; only `answered` carries `answers`, one per visible
   question:

   | Answer | Meaning |
   |---|---|
   | `{"state":"answered","option":"…"}` | One choice |
   | `{"state":"answered","options":["…"]}` | Several, or a ranking in order |
   | `{"state":"answered","other":"…"}` | The user's own words instead of a choice |
   | `{"state":"answered","value":…}` | Everything else |
   | `{"state":"delegated"}` | "You decide": the AI may choose this |
   | `{"state":"skipped"}` | No information; not permission to choose |

   Questions hidden by `visible_when` are not in it. The other three
   outcomes are never consent, a delegation, or a default. The AI goes on
   without the information where it can, or says what is missing.

6. **While it waits (agreed; limits drafted).**
   - The card stands in the chat. It does not take the message field: a
     message sent meanwhile is never an answer and follows the steering and
     queue rules of 0065 and 0037.
   - The bot may do work that does not depend on the answer, as far as its
     CLI runs calls side by side. A turn has one open question card at a time;
     a second `/ask` meanwhile is refused with `conflict`.
   - The first valid answer from any active paired device wins. A later one
     is refused with `conflict`, and every device shows the outcome.
   - Stop cancels the question. It expires after 15 minutes, or after
     `timeout_seconds` (1 to 1800). Any other end of the turn, and a restart
     of the engine, close it as `interrupted`; nothing asks it again.
   - A device that connects again gets every question still open.

7. **Only where somebody asked (agreed).** Cards appear only in turns that a
   user started in the app. Scheduled prompts, check-backs, reports, work
   between bots, and connected apps get `forbidden` at once instead of a wait:
   the bot does what it can and names what is missing. In Slack and Discord
   it can ask in plain text only, and the reply is an ordinary message.

8. **Routes, events, and storage (drafted).** For active devices only:

   | Request | Body or answer |
   |---|---|
   | `GET /api/asking` | `{"requests":[…]}`, the open ones with their prompt, bot, chat, turn, and end |
   | `POST /api/asking` | the answers or `cancelled`, with an optional `remember`; `{"ok":true}` |
   | `GET /api/ai/asking` | `{"bots":[{"bot_id","mode"}]}` |
   | `POST /api/ai/asking` | `{"bot_id","mode"}`, or `{"bot_id","forget":true}` to delete the bot's remembered answers; `{"ok":true}` |

   `ask_requested` holds only the request's random ID. `ask_resolved` holds
   the ID, the outcome, the title, and a summary of at most 1024 bytes for
   people, never the content of a file. They are the only events of an `/ask`.
   Requests are stored in `croffle.asking` (migration `0065`), their answers
   only until the turn ends. The answers of a request have at most 32 KiB.

9. **Remembering is a choice (agreed; form drafted).** In a direct chat the
   user can tick "remember" for single answers. Without the tick nothing is
   kept beyond the chat. A remembered answer belongs to that bot and is given
   to it only in the user's own direct chats, never in group chats, channels,
   or automatic runs. Files, and answers over 2 KiB, cannot be remembered.
   Answering the same question again with the tick replaces the earlier answer
   (`croffle.asking_preferences`, migration `0066`). A bot keeps the 64 newest,
   and a turn gets the newest that fit in 8 KiB. "Forget remembered answers" in
   the bot's settings deletes all of them. This is not automatic
   learning and does not depend on its switches.

10. **How often a bot asks (agreed).** One mode per bot, apart from its
    approvals: `autonomous` (only when it cannot go on well without),
    `balanced` (the default: when the answer makes a real difference), and
    `collaborative` (at each major decision). It is guidance for the model,
    like the rest of what the AI is told: find out what can be found out, do
    not repeat a question, ask independent questions together, recommend with
    a reason, and settle trifles alone. The mode is the setting
    `bot.<id>.asking`, read when a turn starts, under Settings → Bot settings →
    the bot → "Asking". `/manage` has no operation for it.

11. **Notification (agreed; form drafted).** A phone with notifications on
    also gets one when a question waits: `{"kind":"answer_needed","id":"…"}`
    with the same send token, and nothing about the question. It is sent only
    while the question is open and not to a phone that already received it.
    There is no switch of its own. **The hosted gateway is not part of this
    repository** and has to accept the new kind and give it a fixed text. One
    that does not refuses it; the card in the app does not depend on it.

## Alternatives considered

- **Asking in plain text only.** Not chosen: the task ends with the question,
  and choices have to be typed.
- **The CLIs' own question tools.** Not chosen: they differ between Codex and
  Claude Code and know nothing of the app's devices.
- **One card for questions and approvals.** Not chosen: see item 2.
- **Taking the next chat message as the answer.** Not chosen: a message may be
  about something else, and in a group it may be for another bot.
- **Using the recommendation when time runs out.** Not chosen: nobody
  decided it.
- **Keeping questions open across a restart.** Not chosen: the turn that
  asked is gone.
- **Starting with six types and three presentations,** as the proposal first
  suggested. Not chosen: the user agreed to the whole list.

## Consequences

- A bot can stop for a decision without losing its task, and the user can
  answer from another device.
- **Answers leave traces.** They go to the bot's AI vendor and stay in its
  CLI's session files. The engine drops the full answers when the turn ends,
  but the prompt stays in PostgreSQL, the summary in the event log for good on
  every device, and a remembered answer until it is replaced, pushed out by
  newer ones, or forgotten, all in clear and in backups too.
- Remembered answers can only be forgotten all at once, and not listed.
- **A question can be planted.** Text the bot read can make it ask for
  something private. The guard sees only what looks like a credential. The
  user has to judge the question.
- A waiting reply keeps its place in the chat, so queued messages that cannot
  steer it wait too, up to the timeout.
- A bot in an automatic run can come back without a result where a person
  would have been asked.
- How well a model follows the modes, and whether it asks too often, is
  unknown.
- Not verified: a real Codex or Claude Code CLI, in particular how long it
  lets a call wait and whether it works on meanwhile; a real gateway; a real
  phone.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether the limits fit, above all the 15 minutes and the 16 KiB of a file,
  and whether other files should be possible.
- Whether remembered answers should be listed, and changed or deleted one by
  one.
- Whether the mode should also be changeable with `/manage`.
- Whether questions need their own switch for notifications.
- Whether Slack and Discord should get buttons.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
