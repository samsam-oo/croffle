# 0377 — Mentions anywhere and multiline answers

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner direction, 2026-12-31 (summarized from Korean): mentioning another bot
  in a one-to-one chat is a reference, not a call; mentions must work at any
  position, including after Korean text; question-card answers, including the
  free answer, must accept several lines and grow using the existing styling.
- Owner-confirmed designs, 2026-12-31: New chat draft 08 grows downward before
  the first send, keeping the title and first line in place, with a 384px
  desktop / 352px mobile ceiling and earlier text scrolling in short space.
  After the first send the existing chat behavior stays unchanged. Draft 11
  applies to every free-input question card in the app, including Inbox:
  Enter and Shift+Enter insert newlines; only explicit activation of the send
  arrow submits. OS notification quick replies stay unchanged.
- This owner direction replaces the earlier physical-Enter-to-submit draft
  in this proposed record in place; the ADR's name and status are unchanged.
- Drafted, not approved individually: punctuation boundaries, shared-mode
  scope, command isolation and retained answer limits below.
- Amends in part, without rewriting their historical text:
  - [0047](0047-chat-explorer-and-group-chats.md) and
    [0064](0064-several-group-members-answering-at-once.md): user-prose
    mentions, the picker and highlighting are not restricted to the prefix;
  - [0288](0288-mention-any-of-your-bots-in-any-chat.md): one-to-one mentions
    never start guests; private-group mentions still can;
  - [0209](0209-mention-bots-in-shared-chats.md): any-position mentions only
    where mentions already select respondents, without new access;
  - [0116](0116-the-ai-asks-the-user-with-ask.md): text and free answers accept
    multiple lines without increasing their limits, with arrow-only submission
    for free-input question cards in the app;
  - [0202](0202-mobile-tabs-and-new-chat.md) item 4 and
    [0300](0300-calm-floating-chat-layout.md) item 5: the unsent New chat
    composer's downward growth and responsive limits.

## Context

The earlier interpretation of 0288 called another bot from a private direct
chat, replacing the chat's own answering bot and model choice. The owner
clarified that the mention should only tell the existing bot who is being
discussed. A reference must not disclose the chat to another bot's provider.

The picker and routing also disagreed with ordinary writing: mentions after
prose or immediately after Korean text did not work. Moving a mention must
not cut the question, change a command's arguments or make inline prose run
as an action. An AI reply's mention is different from a user's addressing:
its existing single follow-up wave must not expand.

Question cards already have a long-text type, but ordinary text and the free
"Something else" answer also need line breaks. The approved Inbox design uses
Enter for a newline, not accidental submission; the same rule applies to every
free-input question card in the app. Existing answer limits, secret guards,
answer-versus-approval separation and styles remain useful.

The first-message draft previously grew upward on desktop and was docked at
the bottom on mobile. The approved New chat design uses the space below the
draft instead, without changing the composer after the first message.

## Decision

1. **Private one-to-one references.** The chat's own bot always answers on
   its normal model order or the user's chosen override. Mentions of other
   bots at any position are data, not recipients. The AI receives the original
   text and resolved bot names and IDs, including references selected through
   an ID or picker alias, as untrusted data. No mentioned bot starts, receives
   history or joins. Unknown mentions and `@all` remain text. Connected apps'
   direct-chat messages follow the same rule. Historical guest messages stay
   readable; the existing bounded catch-up of old guest exchanges is retained.

2. **Private-group user prose.** Scan the whole message for matching mentions,
   with no restriction on the character before `@`, including Korean text.
   Keep the longest exact, case-sensitive name, `@#<bot ID>`, and lowercase
   `@all` for group members, lead first. Existing duplicate-name handling and
   preference for a member over an equally named non-member remain; an ID
   disambiguates. Any bot of the account can still answer a private group as a
   guest under 0288 and its amendments. Deduplicate in first-mention order;
   without a match the lead answers. Keep concurrent replies, each bot's own
   saved model, Stop for the whole batch and all existing tool/access guards.
   Every addressed bot gets the full prose, with mention identities meaningful
   as data, not merely the suffix after the first name. Unknown or ambiguous
   leading mentions still reject before storing; unknown inline text selects
   nobody.

3. **Token boundaries.** After a matching token accept the end, Unicode
   whitespace, or `,!?;:，。！？、`. Accept a period only when followed by
   whitespace or the end. Thus `안녕@Atlas, 의견은?` matches Atlas, while
   `@Atlas.example` does not match a prefix of an email domain. Longest-name
   matching and the right boundary apply to both names and IDs; no new fuzzy
   matching or case folding is introduced. `@all` remains reserved in groups,
   with a bot named `all` addressed by ID.

4. **Commands and AI follow-ups stay separate.** A typed command is recognized
   only at the start, after the existing whitespace-separated leading mention
   prefix where applicable. Do not scan its arguments to choose recipients,
   remove inline mentions to expose a slash, truncate arguments, or run it for
   several bots. In a private direct chat `@Other /run …` is reference prose,
   not a command for either bot; the existing own-bot-only leading command
   form remains supported. A bot's finished reply can address other members
   only through its leading mentions or `/room call`, under the existing
   one-wave, membership and successful-turn guards. Inline mentions in AI
   prose start nothing.

5. **Shared and friends chats retain their scope.** Use any position only in
   modes where mentions already select respondents: eligible shared-room
   composers and multi-bot private Ask. Preserve the full original prose and
   send explicit recipients. The server's explicit addresses, sharing,
   membership, recipient counts and permission checks remain authoritative;
   text cannot replace an explicit recipient or authorize another bot. Plain
   shared posts ask no bot. Multi-bot Ask still defaults to all selected bots
   and permits narrowing. A former multi-bot Ask remains mention-enabled after
   a departure; an unknown or departed inline-only recipient never falls back
   to asking every remaining bot. One-to-one Ask mentions remain literal; legacy
   rooms still permit only one eligible recipient and treat `@all` literally.
   Delegation always requires its separate explicit choice and confirmation.
   Mentions change respondents, never readers or grants.

6. **Picker and highlighting.** Work at any caret position, including right
   after Korean text, with the existing suggestions and highlighting styles.
   Keep both sides of the draft when inserting a pick; insert a separator
   before following text when needed so the token stays recognizable. Do not
   pick a bot or send when Enter confirms IME composition. In direct chats the
   picker explains that the mention is only a reference, not guest access.
   Keep the direct-chat model choice available.

7. **Multiline answers without larger limits.** Use native growing textareas
   for `text`, `textarea` and free `other` answers, reusing existing styles.
   Text and free answers start at one row; textarea keeps three rows, six in
   review. Existing growth stops at the viewport-relative cap and then scrolls
   internally, including the row-based fallback for Safari. In every free-input
   question card in the app, including Inbox and all card presentations, Enter
   and Shift+Enter add a line on physical and virtual keyboards; neither submits.
   Only explicit activation of the send arrow ("Send answer") submits the
   answer. IME composition and key code 229 never submit. Keep original line
   breaks in the stored answer and AI result. OS notification quick replies
   retain their existing behavior; ordinary chat-message keyboard submission
   is unchanged.

   Limits count Unicode code points, including each line-break character:
   `text` defaults to 500, with explicit `max_length` up to 1000; `textarea`
   defaults to 4000, up to 8000; `other` stays at 500. Explicit minimum and
   maximum constraints still apply. Keep over-limit drafts visible and reject
   submission rather than silently truncating UTF-16 text. Location stays
   single-line and at 300; other field formats and credential/control-character
   guards stay in force. All answers together still fit 32 KiB of JSON, and
   the answer POST limit stays 64 KiB. Defaults undergo the same type, length,
   control and secret checks before a card is stored; an invalid default
   rejects the whole request. Valid defaults remain displayed values, not
   answers without an explicit send. Summaries collapse answer whitespace to
   one line per actual question and stay within 1024 bytes; they do not add
   apparent extra question entries from line breaks.

8. **New chat grows downward before the first send (approved draft 08).**
   While writing the first message, keep the title and first text line in
   place; the field grows downward and its send button moves down. Cap the
   text field at 384px on desktop and 352px on mobile, with an earlier cap when
   the visible space is short, including with an on-screen keyboard,
   attachments or model controls. Only the text scrolls at that cap; growing
   the draft must not push the title or first line upward or the send controls
   out of reach. Reuse existing components and styles. After the first send,
   retain the existing conversation layout, composer growth and message-history
   scrolling. This does not approve Spotlight, reply-waiting or full-reply
   views, or a compact divider.

## Alternatives considered

- **Keep calling a guest in one-to-one chats.** Rejected by the owner's
  clarification; a reference must not change the answering bot or disclose
  the chat to another provider.
- **Normalize a direct mention into a bot call behind the scenes.** Not
  chosen for the same reason. Preserve the original words and attach identity
  data instead.
- **Require a leading space before `@`.** Not chosen: it excludes ordinary
  Korean writing and contradicts any-position mentions.
- **Scan commands and AI replies like user prose.** Not chosen: a command
  argument could change its acting bot, or ordinary AI prose could start
  another turn. These parsers keep their existing purposes and guards.
- **Physical Enter submits short/free answers.** Replaced by the owner's
  approval of draft 11: all in-app free-input question cards use Enter and
  Shift+Enter for newlines and the send arrow for submission.
- **Increase every answer to the long-text limit.** Not chosen: several lines
  need no larger payload or broader permission to collect information.
- **New schema, routes or a placeholder migration.** Not needed: existing
  text, question types and recipient fields carry the behavior.

## Consequences

- References in direct chats stay with the existing bot and its provider.
  Group mentions anywhere can still start several paid AI turns and disclose
  the group's visible history to guests. See [security](../security.md#guest-bots).
- Shared mention placement changes no audience or authority. Anyone already
  permitted to ask a bot still reaches its owner's tools under the existing
  approval settings, as described in [0336](0336-every-turn-has-the-same-abilities.md).
- Multiline answers remain data, never executable commands or approvals.
  They still reach the bot's provider and may appear in the retained summary;
  expanding a field is not additional secrecy.
- No migration, protobuf field, event kind or storage rewrite is required.
  Reserved migration 0180 is unused. Existing migrations and checksums are not
  changed to fill numbering gaps.
- Real AI behavior, native apps, Safari and real Korean/phone keyboards are
  not established by this record. Verification is recorded separately, not
  inferred from the decision.

## Open questions

- Whether the drafted punctuation set and shared scope should change after
  owner review. The confirmed newline/arrow rule and New chat growth are not
  open design choices.
- Whether the retained per-type answer limits fit longer answers. The default
  here is no increase.
- Whether this ADR's drafted details are accepted. See
  [CONTEXT.md](../../CONTEXT.md#undecided-and-proposed).
