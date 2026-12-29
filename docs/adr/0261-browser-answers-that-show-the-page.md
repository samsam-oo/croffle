# 0261 — Browser answers that show the page

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Owner direction: on 2026-12-28 the owner asked in chat to improve the
  bots' browsing. That accepts neither this record nor its details: the
  actions, limits and rules below are drafted.
- Amends, in part (all proposed):
  - [0079](0079-browser-for-bots-on-a-node.md) items 4 to 6 and 8: the
    agent's actions, what an action answers, what is recorded, and what a
    run does when the user takes control;
  - [0086](0086-continue-work-in-the-same-window-and-tab.md) item 4, only
    for the browser: what counts as a new look, and which actions need one;
  - [0238](0238-vault-lock-and-browser-approvals.md) item 3, as kept by
    [0240](0240-vault-provider-browsing-and-device-approval.md) item 4: how
    a turn's own actions follow each other in a protected profile;
  - [0242](0242-browser-action-approvals.md) items 1 and 2: on Auto a look
    follows an action by itself and counts as the fresh snapshot; Manual
    refuses `steps`;
  - [0258](0258-direct-secure-fill.md) items 1 and 2: which snapshot offers
    targets, and what the new looks may show of a filled document.
- Amended in part by [0269](0269-one-call-sign-in-and-no-automation-flag.md) (proposed):
  sign-in notices at the end of answers, and targets that `login` takes itself.
- Amended in part by [0272](0272-masked-secrets-and-one-time-codes-in-chat.md) (proposed):
  item 7 no longer limits looks or waiting for a text on a filled document,
  and lines that look like credentials are no longer withheld.
- Note, 2026-12-29: amended in part by
  [0325](0325-browser-scripts-in-one-call.md) (proposed), item 8: a bot can send
  a script of its actions, which runs outside the page.

## Context

An action answered only the address and title it ended at. To see its
effect the bot took a snapshot after each one, and in a
[protected profile](../security.md#protected-browser-profiles) it had to
before every `click` or `fill`. A page's text was cut at 12 KiB with no way
to the rest. On five public sites a snapshot of the controls alone had 15
to 32 KB, so every one was cut. Lists, checkboxes, hover menus, fields that
react to single keys, and anything without an element had no action, and a
bot could wait only by looking again.

## Decision

1. **Answers show the page.** On Auto, the engine follows each action that
   worked, except the four looks (`snapshot`, `read`, `screenshot`, `tabs`),
   with a look of its own. The answer then says in `observed`:
   - `page`: the page's controls with refs, from the start;
   - `changes`: on the same page, only controls and text that came, went or
     changed, at most 40 lines and 6 KiB, with a count of what was left out.
     Only if this turn already saw the page and nobody else used that
     browser since;
   - `same`: nothing in the controls or text had changed yet.

   The look waits briefly for the page to react, starting its last try
   about 1.5 s after the action. It passes the same checks as an action:
   the running turn, devices, node grant, lock and private chat. If it
   fails, or the user has control by then, the action still counts as done
   and the answer asks for a snapshot. It never turns into a failure. A
   lock or a revoked device after an action was sent answers that its outcome
   is unknown, not that it was refused.
2. **The look counts.** Its refs can be used without another snapshot,
   also in a protected profile, until something else acts in that browser.
   It isn't the first look that 0086 item 7 asks for after the user had
   control. It never offers [secure targets](0258-direct-secure-fill.md):
   those come only from a `snapshot` the bot asks for, without `offset`.
3. **Paging.** `snapshot` and `read` answer pages of at most 20 KiB. If more
   follows, a page ends with `[more: use offset N]`, and the same action
   with `offset` continues. Each page is captured anew.
4. **New actions.**

   | `type` | Fields |
   |---|---|
   | `hover`, `check`, `uncheck` | `ref` |
   | `select` | `ref`, `value`: an option's value or label |
   | `type` | `text`: 1 to 500 characters at the focus; ASCII as key presses, others inserted without key events |
   | `wait` | one of `text`, `ref` (with `gone` until it is no longer visible), `load` (`load` or `networkidle`), each with optional `timeout_ms`; or `ms`. At most 15 s, 10 s by default |
   | `click_at` | `x`, `y`: pixels of a screenshot |
   | `steps` | `steps`: 2 to 10 actions |

   An action with a `ref` follows the rules of `click` and `fill`.
   `click_at` is for what has no ref, such as a canvas or map. It needs a
   screenshot from this turn. Any action but a look uses that up, except
   a `wait` or `click_at` after which nothing on the page had changed. So do
   a new snapshot, another turn's action, and the user taking control.
5. **Several steps in one call.** `steps` runs `click`, `fill`, `type`,
   `press`, `select`, `check`, `uncheck`, `hover`, `scroll` and `wait` in
   order. The turn must have seen the page. All steps are checked first, and
   access again before each one. The run stops at the first failure or
   dialog, when the tab or the address (without its fragment) changes, when
   the user takes control, when Computer use is set to Manual, when access
   is lost, or when the next step may not finish within 100 s in total. In a
   protected profile it also stops when anyone else acted there. The answer
   to a click still names the page the click was on. The engine therefore
   asks again where the browser is: 300 ms after a step that may open a page
   (`click`, `press`, `select`, `check`, `uncheck`), and right before each
   `press`, `type` and `scroll`, the first step included. Before a `wait` it
   doesn't. The answer says how many steps ran, which didn't, and
   which may have had an effect, then shows the page once.
6. **Records and approvals.** The look adds no event. A run is one `ai_tool`
   `/browser steps`, without the types or number of its steps. On Manual
   nothing is read after an action, each action still asks once, and `steps`
   is refused. Approval cards show only the length of a text to type, wait
   for or select. A call that waited while the user had control follows the
   setting at that time.
7. **After a direct fill** the look on that document gives only the limited
   snapshot of 0258. Waiting for a text is refused there, like `read` and
   screenshots, because the answers would reveal the text bit by bit. The
   service keeps the page a bot saw last in memory to compare with, never
   one that received a direct fill.
8. **What stays out.** No scripts from the bot, no uploads or downloads and
   no additional reading on Manual. The live view keeps its set of actions.
   It goes on while an action only waits, except for `networkidle` and, for up
   to 3 s after an `ms` pause, until a page that is just loading has arrived.
   While a dialog is open it shows the picture from before.

## Alternatives considered

- A larger limit without paging: longer pages would still lose their end.
- Always answering with the whole page: simpler, but it would send the same
  text to the model after every action.
- Reading the page after an action on Manual too: the user would approve one
  action and disclose a page with it.
- One approval for a whole run on Manual: the card would have to stand for
  actions whose page the user can't see yet.
- Letting the bot run a script for whatever has no action: it could read and
  send anything on a signed-in page, past every rule above.

## Consequences

- **More page text reaches the AI provider.** On Auto every action that
  worked can add up to 20 KiB of the page, also where the bot wouldn't have
  looked, and a longer page can be read to its end. Lines that look like
  credentials are withheld by the same heuristic as before. Choose Manual
  to approve each look.
- A task takes fewer calls. Each action takes up to about two seconds
  longer.
- **A run acts up to ten times without the model looking in between.** A
  page that changes without another address doesn't stop it, unless a step
  fails there. One that opens in the moment between the last check and a
  key, text or scroll still gets it, although nobody looked at that page. A
  step with a `ref` fails there instead. The bot is told to end a run with a
  step that opens a page, or to wait for a text on it next. With an older
  service there is no such check, only the comparison after each step. The
  guidance puts a step such as buying or sending last and only on request,
  which is not a control.
- **A stopped run is not undone.** The steps before stay done, and the step
  it stopped at may have been carried out although the answer never came.
  The answer says so, but the bot must look before it repeats anything. The
  event log tells only whether the call failed, not how far it went. A run
  that ended early on another page is logged as done.
- `type`, like `press`, goes to whatever has the focus. `click_at` hits
  whatever is at that pixel by then.
- A page that changes between two pages of text can shift: a part can repeat
  or be missed.
- **Update the engine and the browser service image together**, and
  nodes that offer a browser too. With an older service or node, an action
  answers as before and asks for a snapshot, long texts are cut at 12 KiB,
  and `offset` and the new actions fail, except `click_at` and `steps` made
  of older actions. An older engine has none of the new abilities and can't
  fetch a further page.
- The browser image pinned in the
  [Dokploy template](../../deploy/dokploy/compose.yaml) includes this change
  since `preview-edc130781f`. An earlier image behaves like the older
  service above.
- The service's new actions were driven in a real Chromium against a local
  test page and public sites. The engine was tested only against mocks. Not
  tried: both together, a real AI model, and a browser on a paired node.

## Open questions

None yet.
