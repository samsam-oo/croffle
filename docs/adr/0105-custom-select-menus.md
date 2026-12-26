# 0105 — croffle's own menus for select inputs

- Status: proposed
- Date: 2026-12-22
- Deciders: project owner
- Note: on 2026-12-22 the user, with a screenshot of a select that opened
  the dark menu of macOS over the app, asked for every select input to be
  replaced with a custom design (summarized).
- Drafted for this change and not approved by the owner: everything else
  below, namely the look of the menu, its keys and how it closes, and using
  it on phones too.
- Implementation: this record states the contract. It does not say on which
  browsers, systems, or devices it was tested.
- Amends, in part (their texts are not rewritten beyond a note):
  - [0026](0026-settings-window-and-autosave.md) item 2, only that
    `SettingsSelect` is a native select;
  - [0034](0034-ordered-account-and-model-steps.md) item 14 and
    [0036](0036-guided-sign-in-and-models-from-the-clis.md) item 7, only
    that the model of a step is a native select.
- Builds on: [0013](0013-design-system.md) (tokens and shared parts) and
  [0024](0024-tonal-chat-app-design.md) (tonal surfaces); neither is
  changed.

## Context

`SettingsSelect` styled only the closed control. The open list belonged to
the browser or the operating system, with its own colors, font, and
spacing, so it did not match croffle's theme and looked different on every
platform. The account, effort, and chat model lists were already croffle's
own.

## Decision

1. **One menu everywhere (user-directed; phones drafted).** Every select
   input of the web client is the shared `SettingsSelect`, which draws both
   the closed control and its open list. No native select is used, also not
   hidden or as a fallback on touch screens.
2. **Look (drafted).** The closed control stays compact, with its arrow
   beside the value and a long value cut off. The list floats over the page
   in the app's own light or dark tones, marks the current choice with a
   check, and tells the highlighted choice apart from it. It stays within
   the visible screen and scrolls when it is long. Touch targets are at
   least 44 px high.
3. **Choosing (drafted).** Opening the list or moving through it changes
   and saves nothing; only choosing an option does. Escape closes the list
   alone, not the dialog or Settings around it. A press outside or moving
   on with Tab closes it too. The arrow keys, Home, End, and typing the
   start of a label move the highlight, and options that cannot be chosen
   are skipped.
4. **Accessibility (drafted).** The control is a button with the role
   `combobox`, named like the select before it. The list is a `listbox` of
   `option`s that exists only while it is open.
5. **What stays.** The options, their labels and stored values, which
   choices are selects, when a choice is saved (0026 item 6), and the
   engine and its API do not change. There is no new dependency.

## Alternatives considered

- Styling the native list with CSS: listed as an obvious alternative, not
  evaluated in depth; it depends on what each browser supports.
- The system's picker on touch screens and the custom menu elsewhere: not
  chosen; the request covers all select inputs.
- A select component from a library: not chosen; the shared parts can hold
  it without a new dependency.

## Consequences

- The menu looks the same on every platform, but phones lose the system's
  own picker.
- Keyboard, focus, placement, and screen reader behavior that the browser
  provided is now croffle's to maintain and test.
- A new select uses `SettingsSelect`; the rule of 0013 against a raw
  `<select>` in feature code stands.

## Open questions

- Whether this ADR is accepted
  ([CONTEXT.md](../../CONTEXT.md#undecided-and-proposed)).
- How the menu works with screen readers and on real phones.
