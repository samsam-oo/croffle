# 0325 — Browser scripts in one call

- Status: proposed
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction in chat, 2026-12-29 (summarized from Korean): OpenMausBot has
  a tool that runs several browser steps in one script, given to every bot by
  default; add this to croffle too. OpenMausBot is a methodology reference only:
  its public description was read, no code was opened or taken.
- Drafted, not approved individually: everything else below, including the
  interpreter, its process, the calls, the limits and the wording.
- Amends in part [0261](0261-browser-answers-that-show-the-page.md) (proposed),
  item 8: a bot may send a script now, but still none that runs in a page. Its
  items 1, 2, 5 and 6 also hold for a script, as told below.
- Amends in part [0079](0079-browser-for-bots-on-a-node.md) (proposed), item 4:
  one more `type`. Its item 2 stands: nobody can choose a script for the page.
- Amends in part [0242](0242-browser-action-approvals.md) (proposed), item 1:
  Manual refuses a script, as it does `steps`.
- Unchanged: who may use a browser and when
  ([0238](0238-vault-lock-and-browser-approvals.md),
  [0240](0240-vault-provider-browsing-and-device-approval.md)), masking
  ([0272](0272-masked-secrets-and-one-time-codes-in-chat.md)), sign-ins
  ([0269](0269-one-call-sign-in-and-no-automation-flag.md)), the order of calls
  ([0302](0302-parallel-tool-calls.md)), and what counts as use
  ([0310](0310-end-unused-live-browser-views.md)).

## Context

`steps` runs up to ten planned actions on one page. It can't decide, repeat,
read in between or go on on another page. Paging through a list or filling in a
form over two pages still takes a model step for each action, and each answer
brings page text the bot doesn't need.

0261 ruled scripts out because one in the page could read and send anything on
a signed-in site, past every rule. A program that only asks the engine for the
same actions doesn't have that problem.

The program is written by a model that may have read a hostile page. It has to
be treated as hostile itself.

## Decision

1. **One more action.** `/browser {"type":"script","script":"…"}`, also with
   `@<node>`, runs the body of an async JavaScript function of up to 12 KiB. It
   runs in the engine's care, never in the page. On Auto every bot has it,
   without a setting. On Manual it is refused.
2. **What it reaches.** The language, `page`, `sleep(ms)` up to 15 s and
   `console.log`. No network, files, environment, modules, other timers or
   engine internals. `eval` and every way to a `Function` constructor are taken
   out, so that text read from a page can't run as code.
3. **`page` has the bot's own actions,** by the same names and fields: `open`,
   `new_tab`, `tabs`, `tab`, `close_tab`, `back`, `forward`, `reload`,
   `snapshot`, `read`, `click`, `hover`, `check`, `uncheck`, `fill`, `select`,
   `type`, `press`, `scroll` and `wait`. New are `url` and `title`, a shortest
   `wait` that tells where the browser is, and `find` and `find_all`.
4. **Finding elements.** `find({role, name, text, exact, nth})` takes a new
   snapshot and answers the one element that fits, `null` for none, and an error
   for several without `nth`, because a script must not click just any.
   `find_all` answers all. An element has `ref`, `role`, `name`, and the value
   and states the snapshot names. The engine reads them from the snapshot's
   text, of a long page the first five parts. **Installed browser service
   images and nodes need no update.**
5. **Every call goes the way of a single action.** It is parsed and guarded
   alike. Right before it is sent, the engine checks the running turn, its
   devices, the node's grant, the Vault lock and private chat of a protected
   profile, Computer use, and whether a person has control. `ai_screen` and the
   idle clock work as before.
6. **Pages it does not know.** As in `steps`, a script can't see where an action
   led. Before the next call after one that may open a page, the engine gives
   that page the usual moment to come up. `press`, `type` and `scroll` are
   refused while the page is not the one the script last was told of, and so are
   elements found on another page.
7. **Failures.** A failed call throws, and the script may catch it. One that was
   sent and not answered says that its outcome is unknown. Nothing is retried. A
   failure that nothing waits for ends the script before its next call.

   These end it whatever it catches: a person taking control, also if it is
   given back meanwhile, anyone else acting in that browser, protected or not,
   lost access, a lock, Manual, a dialog, Stop, and the limits.
8. **Limits (drafted).**

   | Limit | Number |
   |---|---|
   | Time | no call starts after 65 s; with the last call and the look, 100 s as for `steps` |
   | Calls of `page` | 100 |
   | Computing time | 3 s |
   | Memory | 32 MiB for the interpreter, 128 MiB for its process |
   | Stack | 256 KiB |
   | Returned JSON, console | 16 KiB, 8 KiB; the rest is left out and marked |

9. **A process of its own.** Each script runs in QuickJS (`quickjs-ng` through
   the crate `rquickjs`, both MIT) in a short-lived child of the engine's own
   executable. It has an empty environment and two pipes. Before it reads the
   script it gives up for good: opening any file or socket, starting processes
   or threads, writing files, and computing time and memory beyond the limits.
   It runs at low priority. The engine checks each message from it like a
   stranger's and kills it when the call ends, so Stop is immediate.
10. **The answer** starts with the engine's own words: whether the script
    finished, how many calls it made, which failed and why, and what may have had
    an effect. If it did not finish, also what was done before. Then come the
    returned JSON and the console, and, if it did anything but look, the page
    once as `observed`. If access ended meanwhile, only the first part is
    shown. After a script that looked, the bot's older refs and secure targets
    no longer count.
11. **The log** has one `ai_tool` `/browser script`, never its source, typed
    text, addresses or number of calls. The app shows "Ran a browser script".
12. **Guidance.** Use one script when three or more actions need no look in
    between or a task repeats over a list or pages, and single actions to
    explore. Put buying, sending or deleting last and only on request. After a
    stop read the page before repeating anything. `steps` stays.
13. **Left out:** JavaScript in the page, uploads, downloads, screenshots and
    `click_at`, answering dialogs, and `/secrets`. Sign-ins stay with
    `/secrets`.

## Alternatives considered

- **The interpreter inside the engine.** Simpler and some milliseconds faster,
  but not chosen. QuickJS looks for an interruption only between its own steps:
  in a test, a loop over `new Array(1e6).fill(1.5)` with a limit of 2 s ran for
  46 s. A flaw in its C code would also be in the process that holds the
  database, the keys and every bot's turn.
- **Boa,** in Rust. Not chosen: it limits loops and recursion, but not memory.
- **V8 through `deno_core`.** Not evaluated in depth: far larger, with prebuilt
  binaries or a long build.
- **Starlark or a language of our own.** Not chosen: models write JavaScript
  for browsers well, and errors in an unfamiliar language cost more calls.
- **A system call filter for the child.** Not chosen for now: it needs a list of
  calls per architecture. The limits already deny files, sockets and processes.
- **More actions in `steps`,** such as conditions. It would become a language
  too, a worse one.
- **`find` in the browser service.** Not chosen: every image and node would need
  an update, and the snapshot has all it needs.
- **`page.eval`.** Rejected for the reason in 0261.

## Consequences

- A task that needs no judgement in between takes one model step, and page text
  that the script only used doesn't go to the AI provider.
- **A script acts up to 100 times without the model looking.** On Auto it can
  buy, send or delete in signed-in accounts, as single actions can, only faster.
  The guidance is not a control.
- **What a script reads can go into what it does next,** for example into an
  address it opens, without the model in between. The bot could do the same
  with single actions. A page can't change the script, but it chooses the text
  that the script matches, so it can have another element found.
- A script that stopped is not undone.
- One script counts as one tool call for the limits of
  [0156](0156-stop-replies-that-run-away-with-tool-calls.md).
- The child has the engine's user. Someone who breaks out of QuickJS can't open
  or start anything, but could signal processes of that user. On macOS, used for
  development only, the system may not enforce every limit.
- Three new crates, all MIT: `rquickjs`, `rquickjs-core` and `rquickjs-sys`,
  which holds the C code of quickjs-ng 0.18.0. The interpreter adds about 1.3 MB
  to a release binary, measured with a small program on x86_64. It needs only the
  C compiler that the image's build already uses. For arm64 Linux that program
  was cross-compiled and run in an emulator. The engine image was not built.
- Update only the engine. An older app shows a general line for the call. With a
  browser service from before `wait`, `url` and `title` fail and the engine
  can't notice that a page changed before a key.
- Tried with the real browser service and Chromium against a local test site, in
  three rounds with a development build of the engine. Time of the model is not
  included:

  | Task | Single calls | One script |
  |---|---|---|
  | Fill in and submit a form, read a number on the next page | 7 calls, 4.3 to 4.4 s, 1.8 KB of answers | 1.8 to 2.1 s, 0.3 KB |
  | Read the links of a list over 4 pages | 4 calls, 2.9 to 3.0 s, 2.4 KB | 2.2 s, 0.9 KB |

  A page that came 1.5 s after the click was found as well.
- Not tried: a real AI model, a real site, and a browser on a real node.

See the [tool contract](../documents.md#agent-tool-browser-script) and the
[security limits](../security.md#browser-scripts).

## Open questions

- Whether the owner accepts the drafted details, above all the limits.
- Whether models use this well and at the right time.
