# 0358 — Image files from nodes, and pictures made by every bot

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-30 (summarized from Korean): add image
  generation, with what the plan before it recommended. A bot sends an image
  file that is on a node straight into the chat. Claude bots make pictures too,
  through a connected Codex account and without a new API key. The chat shows
  that a picture is being made, and why one was not. And for each bot the user
  chooses who makes its pictures the way they choose its model order:
  automatic, a list in order, or off. A bot never leaves that list without
  saying so.
- Drafted for this change and not approved individually: everything else below,
  namely every number, the names of requests, codes and events, the details of
  the order and of passing on, choosing accounts and not models, when Codex uses
  its own tool, making large pictures smaller, and the operations of `/manage`.
- Implementation: this record states the contract. It does not say that the
  contract is tested.
- Amends, in part (their texts are not changed beyond a note):
  - [0113](0113-images-in-chat-in-both-directions.md) items 8 and 10: Claude
    bots have pictures made too, Codex's own tool is on only in some turns, and
    `/images` takes files from nodes;
  - [0157](0157-show-a-screenshot-the-ai-just-took-in-the-chat.md): its rejected
    alternative "Reading a picture from a file on a node" is now chosen for
    files that are on a node already. Screenshots stay as they are;
  - [0335](0335-same-tools-and-prompt-for-every-run-of-a-session.md) items 2 and
    4: whether a Codex turn has its image tool follows the bot's setting and the
    account that answers, still not what started the turn.
- Extends [0104](0104-the-ai-manages-croffle-itself.md) with two operations and
  [0314](0314-token-use-of-every-ai-run.md) with a kind of run.

## Context

A bot that made a chart on a node could not show it. `/images` took a public
address, a small `data:` URL or a screenshot, so the file had to be uploaded
somewhere first or copied out in pieces.

Only bots on Codex could make pictures, and only while a Codex account answered.
A Claude bot had to decline, also with a Codex account connected beside it. While
Codex drew, the chat showed nothing for minutes, and when no picture came, the
bot often had no reason to give.

The pinned Codex CLI 0.180.0 was run against a local stand-in for its service,
with no account:

- The CLI fixes the image model (`gpt-image-2`), its quality and its size. The
  chat model only writes the prompt.
- With models that use code mode, the image tool sits inside a script that is
  put aside after 30 seconds. The model can then end its turn, and the picture is
  lost.
- Only a used-up image allowance is reported as such. Any other failure is told
  to the chat model alone, as text, and the turn still ends as completed.
- With a free plan or an API key as the login the tool is missing.
- A finished picture can be larger than the 4 MiB a chat takes. One of 9 MiB
  arrived whole.

## Decision

### Files on a node

1. **One call.** An entry of `/images` can be `{"path":"plots/result.png"}`, with
   `"node"` when the bot has several nodes. The engine reads the file from the node,
   checks that it is a PNG or JPEG, and stores it unchanged. The limits of 0113
   apply: 6 images, 4 MiB each, 8 MiB together.
2. **The rules of `/read`.** The node needs the `files` permission and has to be
   open to the bot, and the node itself decides which paths it gives. It asks only
   where `/read` would: with "Commands and files" on Manual, for a path that looks
   sensitive. That card names the node and the path.
3. **A reason the bot can pass on.** When the file cannot be shown, the bot learns
   whether it is another format, too large, damaged or missing, or whether the node
   is offline.

### Who makes a bot's pictures

4. **Three choices per bot,** in the setting `bot.<id>.images`:
   - *Automatic,* the default: the Codex accounts of the bot's model order, in that
     order, then every other Codex account by ID.
   - *Chosen:* a list of Codex accounts in order, at most 32. No other account is
     ever used. If every account in it is removed, the list stays empty and the bot
     makes no pictures. It does not turn into Automatic.
   - *Off.*
5. **Accounts, not models.** The CLI fixes the image model, so there is none to
   choose.
6. **Passing on is limited and visible.** The next account is tried only when the
   one before is signed out, has used up its allowance, or has no image tool, or
   when the run failed before drawing began. It is never tried after a refusal, a
   timeout, a picture that is too large, or any other failure once drawing began.
   The answer to the bot and the step in the chat name each account that was passed
   over and why.
7. **A used-up allowance is remembered** until the time the provider gives, or for
   5 minutes, so that not every request asks again. A new sign-in of the account or
   a restart of the engine ends it.

### Making a picture

8. **`/images {"op":"generate","prompt":"…"}`** works for every bot, whichever
   provider answers. The prompt has at most 8 KiB. Up to 5 reference pictures can go
   along: any entry `/images` can show, and pictures already in this chat.
9. **A run of its own.** The engine starts the drawing account's CLI for one
   short-lived conversation that holds the prompt and the references. It has no
   shell, no `croffle` tool, no web search and no node, and sees nothing of the
   chat. It takes at most 10 minutes. The CLI tells the reason of most failures only
   to its model, so that model is asked to repeat it word for word. If what it says
   is not understood, the reason is `failed`.
10. **Codex draws by itself only when it is first in the order.** If the account
    that answers is the first one in the bot's order, Codex keeps its own image
    tool, which sees the pictures of the conversation. In every other turn that tool
    is off and the bot uses item 8. So no picture comes from an account the user put
    second or left out. This depends on the setting and the existing accounts only,
    not on limits or sign-ins, because another list of tools costs the prompt cache.
    If its own tool fails or its allowance is used up, the bot may try item 8 once,
    which can pass on to the next account, but not after a refusal.
11. **The tool waits until the picture is done.** `image_gen` is listed in
    `features.code_mode.direct_only_tool_namespaces`, which takes it out of the
    script that gets put aside.
12. **Too large is made smaller.** A picture beyond the limits of a chat (4 MiB, 8000
    pixels a side, 40 million in all) becomes a PNG that fits, and the answer and the
    step say so. Over 9.5 MiB or 64 million pixels it is `too_large`. Other formats
    than PNG and JPEG are not accepted.
13. **No approval for drawing.** It contacts only a provider the user connected.
    References follow the rules for showing them, so an address or a file from a node
    can still ask.
14. **Where it shows.** In a chat of the app the picture is stored like any other. In
    Discord and Slack it is posted in the conversation, if the bot may upload chat
    images there, and not stored. A webhook's turn and a friend's room have no place
    for one: there `/images` makes none. Codex's own tool can still draw one, which is
    dropped. Outside the app the answer itself says when a picture is missing and why.

### What shows

15. **A step while it is made.** A generation starts with `ai_tool`
    `/images generate`, Codex's own included. It ends with a `result` naming the
    account, whether the picture was reduced and who was passed over, stored together
    with the picture, or with an `error` naming the reason:

    | Code | Meaning |
    |---|---|
    | `off` | Pictures are off for this bot |
    | `no_account` | No Codex account is connected |
    | `none_chosen` | None of the chosen accounts exists any more |
    | `signed_out` | The account is signed out, signing in or removed |
    | `limited` | Its image allowance or usage limit is used up |
    | `unsupported` | It has no image tool, as with a free plan |
    | `refused` | The provider or the model declined |
    | `timed_out` | It took too long |
    | `too_large` | Too large for a chat, also after it was reduced |
    | `unfinished` | The turn ended first |
    | `failed` | Anything else, such as no connection |

16. **Nothing private in these events.** They hold codes and account IDs. The prompt,
    an address and what the provider said are not in them, and a path only in the text
    of an approval (item 2). What the provider said goes to the bot alone, short,
    checked by the secret guard and marked as untrusted.
17. **The bot does not talk its way around a refusal.** It is told to report one and
    not to reword the prompt to get past it. This is guidance, not a control.
18. **Settings and use.** The choice is under Settings → Bots → the bot → General →
    Image generation. `GET` and `POST /api/ai/images` read and store it. With
    `/manage`, `image_accounts` reads it, and `set_image_accounts` changes it under
    "Croffle settings". Each run of item 9 is a row of the kind `image` in the record
    of token use (migration `0163`).

## Alternatives considered

- **An OpenAI API key.** It would offer a choice of model, size and quality. Not
  chosen: the owner wants no new key, and it would be billed separately.
- **Choosing an image model.** Not possible: the CLI fixes it.
- **Moving to any account that works.** Not chosen: the owner wants the list to hold.
  It would use the allowance of an account the user kept out, and send the prompt to
  it.
- **Asking the next account after a refusal.** Not chosen: that looks for an account
  that lets it pass.
- **Codex's own tool whenever a Codex account answers.** Not chosen: a bot whose list
  names another account would draw with the one that happens to answer.
- **Converting WebP and other formats on the engine.** Not chosen: another decoder for
  untrusted files. The bot can convert the file on its node.
- **Sending any file from a node into the chat.** A decision of its own, not part of
  this one.
- **The picture, or a preview, in events.** Not chosen: they have at most 64 KiB, and
  every device replays them.

## Consequences

- **Prompts and reference pictures go to OpenAI** under the account that draws, also
  for a bot that runs on Claude. That holds too for what a message in a channel, a
  webhook, a friend or a connected app makes a bot do.
- **Nobody is asked before a picture is made,** and it uses the allowance of that
  account. Automatic can use a Codex account that the bot's model order does not name;
  a chosen list prevents that. Only Off stops a bot from making pictures.
- **Copies stay outside the chat.** Codex keeps the pictures it makes in
  `generated_images/` of the drawing account's profile. A prompt is not in the event
  log, but the CLIs' own session files can hold it. Archiving a chat removes none of
  this.
- **A file from a node becomes part of the chat.** Every paired device can open it, and
  it stays in the database and its backups. There is no way yet to delete one image.
- **Codex's own tool gives fewer reasons.** Except for a used-up allowance the CLI
  reports none, so a refusal shows as `failed` in the chat, and only the bot knows more.
- The first message of each chat after this update writes its prompt cache anew. In
  Codex chats the same happens when the setting changes, or when another account becomes
  the first in the order.
- A Codex bot whose answering account is not the first in the order draws through a run
  of its own, which sees only the references the bot names.
- A picture can take minutes, during which the reply waits.
- A new version of Codex has to be checked for the names of the feature, the tool and
  the config keys ([quality.md](../quality.md)).
- **Not verified with a real account:** the pictures themselves, how long they take, how
  limits and refusals read, and how real models use the guidance.

## Open questions

- Whether this ADR, with its drafted details, is accepted.
- Whether 10 minutes, 5 references and the 5 minutes after a limit fit real use.
- Whether generation should get an approval category or a daily limit of its own.
- Whether bots should send other files from a node into the chat.
- Whether chat images should be deletable or expire
  ([0113](0113-images-in-chat-in-both-directions.md)).
