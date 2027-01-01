# 0106 — Visible progress and Stop in Slack threads, and Discord threads opened first

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Amended in part by [0395](0395-turns-that-end-without-a-reply.md) (proposed; owner decision, 2026-12-31): a new Discord thread opens only once something is posted in it, and typing shows in the channel until then.
- Owner direction, 2026-12-22 (summarized from Korean):
  - use Slack's agent features, so that people see what is happening while
    the bot works and uses a tool;
  - on Discord, when the answer belongs in a new thread, open the thread as
    soon as the message arrives, and type and answer in it.
- Drafted for this change and not approved by the owner: everything else
  below, namely the steps and their wording, when the plan appears, who may
  stop an answer, the order of the fallbacks, the one lookup an answer in
  Slack may make and its limits, and the title of a Discord thread.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Supersedes, in part, for Discord and Slack connections only:
  - [0087](0087-typing-shown-in-channels-and-channel-messages-kept-out-of-the-app.md)
    item 4, only that the channel shows the typing until the answer opens
    the thread; items 5 and 6, only what a Slack thread shows first. The
    status and the message "입력 중…" stay as fallbacks, and the message as
    the way outside threads;
  - [0076](0076-channel-connections-owned-by-one-bot.md) item 5 and
    [0097](0097-open-defaults-and-live-context-in-channels.md) items 5 and
    8, only that the run of an answer has no tool at all: in Slack it may
    have the one of item 5 below;
  - 0076 item 4, only that the answer is what opens a thread on Discord.
- The texts of these ADRs are not rewritten beyond a note.
- Superseded in part by:
  [0115](0115-read-older-discord-and-slack-messages.md) (proposed), only
  that the lookup of item 5 is the one tool an answer can have, and only in
  Slack: where "Read platform history" is on, an answer on either platform
  may also read older messages of its own conversation. The text below is
  unchanged.

## Context

Under 0087 a Slack thread shows the status "입력 중…" through
`assistant.threads.setStatus`. It says that the bot is busy, not with what.
Slack has since replaced the method by
[agent sessions](https://docs.slack.dev/ai/agent-sessions), which add a
"working" state with a stop button, and offers
[streams](https://docs.slack.dev/reference/methods/chat.startStream) that
show a plan with tasks.

On Discord an answer that belongs in a new thread opened it only when it
was posted. Until then the typing showed in the channel, away from where
the answer appeared.

Forces:

- An answer to an outside message is one isolated run without tools (0076
  item 5). There was no tool use to show, and invented steps would mislead.
- People outside must not gain a way to make the bot act, or to see more
  than they see now.
- Everyone in a channel sees the progress, so it must not carry the
  question, notes, or anything a model wrote on the way.
- Slack grants agent features per app and workspace. An app set up under
  0076 must go on working without them.

## Decision

1. **Slack threads show real steps.** While the bot answers a person in a
   thread, direct messages included, the engine sets the session to
   `processing` with
   [`agents.sessions.setStatus`](https://docs.slack.dev/reference/methods/agents.sessions.setStatus)
   as soon as the message is accepted. After one second, or at once when a
   lookup starts, it opens a stream (`task_display_mode` `plan`) whose tasks
   follow what the engine is doing: "대화 내용 확인" (reading the
   conversation), "답변 작성" (writing), "최근 대화 다시 확인" (one per
   lookup of item 5), "새 소식 반영" (writing anew, 0097 item 5), and "답변
   점검" (the last checks). A step appears only when it takes place, and a
   lookup that failed is shown as failed.

2. **Nothing private in the steps.** They are fixed Korean texts of the
   engine, like "입력 중…". They never contain the question, a name, an ID,
   what was read, or a model's text or reasoning. The answer is not shown
   while it is being written: it is added once, after the check for
   credentials and the "Channel messages" approval, when the engine closes
   the stream with
   [`chat.stopStream`](https://docs.slack.dev/reference/methods/chat.stopStream).
   The steps stay above it. An answer with a web address, or one whose
   closing call Slack definitely refuses, is an ordinary message in the
   thread instead, and the steps are closed without it. Without an answer
   the steps stay alone, unfinished ones marked as failed.

3. **Stop.** If the Slack app is subscribed to
   [`agent_session_stopped`](https://docs.slack.dev/reference/events/agent_session_stopped),
   Slack shows its stop button. The engine accepts the event only over the
   connection's own Socket Mode link, and only from the person whose
   message is being answered, in that thread, during that answer. Anybody
   else's click, and one that belongs to an earlier answer, does nothing
   here. A stopped answer is not posted, not even late. It is recorded as
   stopped, not as failed, and gets neither the "answered" nor the "failed"
   reaction. The message still counts toward the limits and stays in the
   context of later answers, and waiting messages still get theirs. Once
   the answer is being posted, a stop event no longer counts.

   Only such an event stops an answer. Slack also closes an open stream by
   itself, for example when the button is pressed, and does not document who
   can press it. A stream that turns out to be closed is therefore no sign
   that the person who asked stopped the answer (item 4).

4. **Best effort, with fallbacks.** "Show the bot typing" turns all of this
   on and off; there is no new setting.
   - Where Slack refuses the session, or twice in a row does not say
     whether it took it, the engine uses the thread status of 0087 and then
     the message "입력 중…", both without steps.
   - Where the stream cannot be opened, the session status stays and the
     answer is an ordinary message in the thread. The same holds after 9
     minutes, one before Slack ends a stream: the steps are removed first,
     or closed if Slack does not confirm that.
   - A thread answer that is also shown in the channel, and a channel
     message without the sender's workspace, which a stream needs, get the
     session status but no steps.
   - Outside threads and for other bots, things stay as in 0087.
   - Where Slack says that the stream is already closed, when a step is
     added or the answer is, the steps end there. If the person has not
     stopped the answer and the connection is unchanged, the engine sets the
     session back and posts the answer once, as an ordinary message in the
     thread. If the connection was changed or turned off, nothing is posted.
   - When it is unclear whether Slack took the final answer, the engine
     deletes that message and posts the answer once more only after Slack
     confirmed that it is gone. Otherwise it posts nothing more and the turn
     failed.
   - However the turn ends, the session goes back to `active`: with the
     stream, or by a call of its own where there is no stream or Slack
     closed it. That is tried up to three times and can fail.

   Only `chat:write` is used. croffle does not declare the Slack app as an
   agent, change its name or picture, or set session titles and suggested
   prompts. Whether to turn on the agent features is the user's choice. For
   an app with Slack's older Assistant view that means
   [switching from `assistant_view` to `agent_view`](https://docs.slack.dev/ai/migrating-to-agent-messaging),
   which cannot be undone. The fallbacks do not need it.

5. **One lookup for answers in Slack.** To answer from the newest state,
   the AI may ask the engine for the conversation once more while it
   writes. This is the only tool of the run:
   - it exists only for a person's message in Slack, in a thread or not,
     with or without "Show the bot typing", and only where "Keep
     up while answering" (`live_updates`) is on and the bot reads earlier
     messages (`context` above 0);
   - it is the single action `/channel-context` of the `croffle` tool, with
     no parameter. The AI cannot name a channel, a person, or a time;
   - the engine returns what the same answer may quote anyway: the same
     place, people, sources, age, and size, checked again at that moment,
     quoted as untrusted text. It has no MEMORY, USER, documents, or other
     chats;
   - it works at most twice per answer. Every other action is refused,
     nothing reaches the tools a chat in the app has, and a run that calls
     the tool more than eight times is ended.

   No nodes, files, shell, web, MCP servers, other bots, or posting. The
   run stays isolated and leaves no session behind. Discord, webhooks,
   other bots, and all other answers have no tool, as before.

6. **Discord: the thread first.** When a message is to be answered in a new
   thread, the engine opens it from that message right after accepting it,
   before the typing and the AI, also with typing turned off. Typing and
   answer are then in the thread. The title is the message's first line
   that has text without mentions and other markup, up to 80 characters, or
   "대화" if there is none or the text looks like a credential. It never
   comes from the AI. If the thread cannot be opened, nothing is posted in
   the channel instead and the AI is not run: the turn failed. A thread
   that is there already for this message is used and keeps its title.
   Messages the bot does not answer open none. Existing threads, forum
   posts, direct messages, and answers in the channel stay as they were,
   and so does a thread the agent opens with its `reply` action.

## Alternatives considered

- **Tools of the app, so that there is more to show.** Not chosen: people
  outside could make the bot act, which 0076 rules out.
- **Showing steps without any tool, on a timer.** Not chosen: it would
  claim work that does not happen.
- **Streaming the answer while it is written.** Not chosen: text would be
  public before the check for credentials and the approval, and an answer
  written anew (0097) could not be taken back.
- **Letting everyone in the thread stop an answer.** Not chosen: a
  bystander could keep the bot from answering somebody else.
- **Requiring Slack's agent features.** Not chosen: apps already set up
  would show nothing, and Slack ties some of them to paid plans.
- **Posting in the Discord channel when the thread cannot be opened.** Not
  chosen: the rules say where an answer goes.
- **Opening the Discord thread only once the answer is there, with the
  typing in the channel.** That was 0087; the owner asked for the
  opposite.

## Consequences

- People in a Slack thread see what the bot is doing and can stop their own
  answer, if the app is set up for it. The new event has to be added by
  hand in every Slack app; without it there is no stop button.
- **The answers in Slack are no longer entirely without a tool.** The tool
  reads what the answer could quote anyway. A message injected into the
  conversation can at most cause those two reads.
- A lookup makes an answer slower and uses more of the AI account.
- Everybody in the thread sees the steps, and Slack keeps them with the
  message.
- Slack ends a stream after 10 minutes and a `processing` session after an
  hour. If the engine stops in the middle, the display can stay that long.
- Somebody else's press on Stop may close the visible steps, but the answer
  still comes, as an ordinary message. The same happens if Slack closed the
  steps for the person who asked but the stop event never reached the
  engine: then an answer they meant to stop is posted.
- It is not documented whether Slack deletes a message that is still
  streaming. If not, an answer whose posting is unclear stays failed, though
  it may be there.
- Two answers at work in the same thread can clear each other's working
  state for up to 90 seconds.
- Slack lists sessions for the people in them and shows a session's status
  to everyone in the channel.
- A Discord thread stays, without an answer, when none follows: after a
  failure, an answer held back by a Manual approval, or a change of the
  connection. The engine does not delete it.
  Opening it needs the permission "Create Public Threads" before anything
  else happens, so without it these messages get no answer.
- The texts are Korean whatever the language of the channel.
- Not verified: no real Slack or Discord was used. The behavior of Slack's
  methods comes from its documentation.

## Open questions

- Whether this ADR is accepted.
- Whether the steps should follow a language setting.
- Whether Discord answers should get the same lookup.
- Whether the owner's own confirmed account should ever get more tools,
  as 0076 and 0097 leave open.
- See [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
