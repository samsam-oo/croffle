# ADR-batch25-modals — One dialog and one bottom sheet

- Status: proposed
- Date: 2026-12-31
- Deciders: project owner
- Owner decisions: every dialog gets a better design by one rule, from
  alternative A of the drafts: a tidy centered window with the same sizes,
  spacing and button places, a sheet from the bottom on phones. A sheet that
  may close goes down when the user presses above it or swipes down. With
  changes in it, the app first asks whether to discard them.
- Drafted, not approved individually: the widths, the width at which the sheet
  starts, how a swipe is recognized, and which dialog has which closing rule.
- Amends in part [0202](0202-mobile-tabs-and-new-chat.md) (the forms for a new
  folder and for adding a friend, which are sheets below 48rem instead of
  64rem) and [0268](0268-smooth-following-pane-slides-and-exits.md) (the
  handle of a sheet is no longer the only place to swipe).

## Context

The shared dialog had a width relative to the window, one padding for all and
no fixed parts. About fifty screens overrode it, each in its own way: titles in
three sizes, Cancel in three looks or missing, Save sometimes below the end of
a long form. On a phone some forms were sheets and others small windows in the
middle. A sheet followed a finger only on a handle 20px high, and a press or a
swipe threw away what had been typed.

## Decision

1. **Three widths.** 400px for a question, 448px for a form or details, 672px
   for a page of text or tables, or what the window leaves. A screen chooses
   one of them and sets no width, padding or title size of its own.
2. **Three parts.** The title with Close, and the buttons, stay in place. Only
   the part between them scrolls. Cancel comes before the main button, at the
   right end of the window.
3. **A sheet on phones.** Below 48rem every such dialog is a sheet from the
   bottom with buttons over its whole width. A form has no Cancel there, since
   Close is in the corner. A question has no Close, but its main button above
   Cancel.
4. **One question.** Every short question is `ConfirmDialog`, details and the
   forms about them are `DetailDialog`.
5. **How it closes.** Each dialog has one of these rules:
   - Free, the default: a press outside, Escape, Close, and on a sheet a swipe
     down.
   - Free, with changes in it: the same, but it first asks “Discard your
     changes?”. Cancel does not ask.
   - Busy: none of them while something is being saved or deleted that must
     not be left halfway.
   - By its buttons only: no press outside and no swipe, for secrets, keys,
     codes, one-time links and approvals. Close and Escape work. Such a sheet
     has no handle.
6. **The swipe** starts anywhere on the sheet, in what scrolls only at its top,
   but not on a slider, in the field being written in, or on something that is
   dragged itself. It closes from 56px on, or from 16px on if it is fast.
7. Dialogs with secrets keep their immediate end without an exit.

The picker of recipients, the list of running jobs, the profile of a bot and
the image viewers keep their own layouts.

## Alternatives considered

- B, a grouped list as in the iPhone's Settings with its buttons at the top,
  and C, a panel from the side with questions in a bubble: drafted for the
  owner, who chose A.
- Asking on Cancel too: not chosen. Cancel already says what it does.
- Refusing to close a changed form by a press outside: not chosen. The owner
  chose the question.

## Consequences

- New screens get the design without classes of their own.
- The question does not cover Back in the browser or on Android, nor the
  address changing under an open form.
- Only the web client changes; an engine deployment delivers it.
- iOS sends a tap on the dimmed page only to what takes clicks, so the scrim
  now does. This and the swipe are not tried on a real iPhone.

## Open questions

None yet.
