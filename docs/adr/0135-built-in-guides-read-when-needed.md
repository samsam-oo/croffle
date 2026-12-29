# 0135 — Built-in guides read when needed

- Status: proposed
- Date: 2026-12-24
- Deciders: project owner
- Owner direction, 2026-12-24: move the bulky croffle instructions out of
  every turn into built-in skills that the AI reads when it needs them.
- Drafted for this change and not approved by the owner: everything else
  below, namely what stays in every turn, the guides' names and contents,
  how they are read and paged, that no list names them, and the exception
  for channel answers.
- Implementation: this record states the contract. It does not say that
  the contract is tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0038](0038-built-in-memory-skill.md) items 1 to 3: the text of every
    turn is a short core, and the details it held are in guides read on
    demand. How the core reaches each CLI, that nobody can edit or delete
    it, and that it is current after an upgrade do not change;
  - [0039](0039-agent-history-task-skill-and-node-tools.md) item 8: the
    details about its tools are in guides too;
  - [0104](0104-the-ai-manages-croffle-itself.md) item 11, only that the
    tool's description lists the operations of `/manage`: in app turns it
    names the action, and the operations are in the guide `manage`.
- Where another earlier ADR says that the built-in text or the tool's
  description teaches the AI something, the core or one of the guides may
  now hold it. What it teaches does not change.
- Builds on the guide `manage` of 0104 item 11, whose text and use are
  unchanged.
- Superseded in part by:
  [0151](0151-built-in-guides-for-discord-and-slack-answers.md) (proposed),
  only item 5, and in item 2 that the guides share their text with a full
  description: answers in Discord and Slack get a short description too and
  read the guides. The text below is unchanged.
- Amended in part by:
  [0276](0276-built-in-guides-for-help-and-project-checks.md) (proposed), only
  item 2: two more guides, `croffle-help` and `verify-project`.

## Context

Since [0038](0038-built-in-memory-skill.md) every chat turn carries one fixed
text on how the AI works with croffle. It began with memory. Every new
feature added a section, and the text grew to about 52 KB. The description of
the `croffle` tool also explained every action in full. All of it went to the
AI vendor with every message, also with a plain question that needs no tool.

[0104](0104-the-ai-manages-croffle-itself.md) already did it differently for
`/manage`: a few lines in every turn, and a guide the AI reads when it is
about to use it.

Forces:

- Safety rules, talking with the user, and quiet, correct remembering have
  to hold in every turn, also in one where the AI reads nothing.
- The AI has to know that a feature exists and where its guide is, or it
  will not look.
- An answer to a Discord or Slack message with app tools gets the tool's
  description but not the built-in text
  ([0129](0129-open-memory-and-full-context-by-default.md)).

## Decision

1. **A short core in every app turn.** Direct and group chats in the app,
   with Codex and Claude Code, get `engine/src/ai/memory.md` as before, but
   it holds only what always applies: how to talk with the user, where
   things belong, the basics of memory, when to act and what not to do in
   turns nobody watches, the safety rules, and which guide to read for which
   work. The description of the `croffle` tool is short in these turns too:
   the form of each action, the fault codes, and how to read a guide.

2. **Fourteen more guides.** They are fixed texts of the engine
   (`engine/src/ai/skills/<name>.md`), read by name like `manage`, for
   example `/skill {"op":"read","name":"browser"}`:

   | Name | Covers |
   |---|---|
   | `memory` | `/doc`: remembering, correcting, forgetting, documents, search |
   | `thread` | `/thread`: notes for one direct chat |
   | `history` | `/history` |
   | `task` | `/task` |
   | `schedule` | `/schedule`, check-back and scheduled turns |
   | `bots` | `/bots`, and `/room call` in group chats |
   | `skill` | `/skill`: the user's own skills |
   | `nodes` | `/nodes`, and `/run`, `/read`, and `/write` on a node |
   | `computer` | `/computer`: a node's screen |
   | `browser` | `/browser` |
   | `ask` | `/ask` |
   | `images` | `/images` |
   | `channels` | `/discord`, `/slack`, and `/webhook` in general, and rooms linked through the environment |
   | `mcp` | `/mcp` |

   Each joins the advice on when and how to use an action with the full
   reference of its fields and answers. Where the full tool description has
   such a reference, the guide uses the same text, so that the two cannot
   drift apart. `computer` holds its whole reference itself.

3. **Read by name, never listed.** Every bot can read these guides without a
   grant, a permission, or an approval. Like `manage`, they are named by the
   core, not by `/skill list` or the list of active skills in a turn. They
   are no documents: they have no ID, cannot be created, changed, enabled, or
   disabled, and are separate from the skills of a bot, which are read by
   `id`. A long guide comes in pages, continued with `content_offset` set to
   the last `content_next`.

4. **A guide allows nothing.** It holds nothing about the user or this
   engine's setup. Reading one gives no access, answers no approval, and
   turns nothing on. Actions, approvals, grants, scopes, and permissions are
   checked as before, whether or not the AI has read the guide.

5. **Channel answers keep the full description.** An answer to a Discord or
   Slack message that may use app tools does not get the core, so nothing
   would point it to the guides. It keeps the full description of the tool.
   Answers without app tools keep their few lookups and their own
   description. What a channel turn may do does not change.

6. **The guides of the providers stay.** `discord`, `slack`, `webhook`, and
   `telegram` ([0076](0076-channel-connections-owned-by-one-bot.md)) keep
   their texts and remain readable only for bots that may use that provider.
   `channels` is the general guide for every bot; it reaches no channel by
   itself.

## Alternatives considered

- **Leave everything in every turn.** Not chosen: it is sent with every
  message and grows with every feature.
- **Create the guides as skills of each bot.** Not chosen: they could be
  edited or disabled, would need a migration, and would be out of date
  after an upgrade ([0038](0038-built-in-memory-skill.md)).
- **Name them in `/skill list` and the list of active skills.** Not chosen:
  the core already names them, and they would mix with what the user set up.
- **Let the engine pick guides from the message.** Not evaluated in depth: it
  would have to guess what a turn will need.
- **Short description for channel answers too.** Not chosen: without the core
  they would have neither the reference nor a pointer to it.

## Consequences

- A turn that needs no special feature sends less fixed text. One that needs
  a guide makes an extra tool call and then carries that guide's text in its
  session. How much this saves over a whole chat was not measured.
- Reading a guide is an ordinary `/skill read` step in the chat.
- Using a guide depends on the model. One that skips it may get a field
  wrong and be answered with a fault code, or miss advice that is not
  enforced. The rules that matter for safety are therefore in the core, and
  the engine enforces its checks in any case.
- The next turn of an existing chat gets the new core. A resumed Codex chat
  keeps the longer tool description it was started with; it stays correct,
  since no action changed.
- A new feature needs its line in the core and its guide, and its reference
  has to be in the full description for channel answers.
- No database, API, or app change.
- Not verified: no real AI CLI was used with the guides.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- How reliably models read the right guide first, in Korean and English.
- Whether channel answers should get a short core and the guides too.
