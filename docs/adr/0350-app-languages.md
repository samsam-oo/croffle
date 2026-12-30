# 0350 — English and Korean in the app

- Status: proposed
- Date: 2026-12-30
- Deciders: project owner
- Owner direction in chat, 2026-12-30 (summarized from Korean): the app is to
  be available in more than one language, English and Korean first, starting
  with the language of the system, with a choice in Settings.
- Drafted for this change and not approved individually: everything else
  below.
- Amends in part [0150](0150-mac-app-without-the-keychain-and-saved-view-settings.md)
  item 5 and [0297](0297-light-dark-and-system-on-every-device.md) item 1 (both
  proposed): the apps keep a fourth value. Their texts are unchanged.

## Context

Every text of the app is English and stands where it shows. Many people change
those files at the same time, so the texts need a place where they rarely
collide, and a check that no language falls behind.

## Decision

1. **Texts live in `web/src/i18n`**, one file per area and language. English
   names the keys. A missing key or parameter fails the type check; a left-over
   key or another parameter in Korean fails a test. No new dependency: `Intl`
   gives plurals, dates, numbers and lists.
2. **The system's language is the start**: Korean if the browser's first
   language is Korean, else English. Settings → General → Appearance →
   Language offers System, English and 한국어.
3. **English is part of the app, Korean a separate download.** The first
   render waits for it, so no English shows first. If it cannot be loaded the
   app starts in English, and a change in Settings says so and changes nothing.
4. **A change applies at once, without a reload.** The page renders again in
   place: drafts, the open chat and connections stay. `<html lang>` follows.
   A lint rule refuses the ways in which a text would stay in the old language.
5. **The choice belongs to the device**, as the theme does: `croffle.language`
   in `localStorage`, and in the apps also `language` in `preferences.json`.
   The app marks the page (`data-croffle-language`) if it keeps it. An older
   app refuses unknown values, so the page does not send it there.
6. **Dates and numbers** follow the language of the app, in the region of the
   browser if that has the same language (`en-GB`).
7. **Everything a person reads is in both languages**: the app, its start
   screens, the engine's alerts and Inbox, and the native apps. A device reports
   its language with `POST /api/inbox/alerts`; the engine keeps it on
   `croffle.devices` (migration `0170`), English until then. Native texts follow
   the system's language. `pnpm --dir web run i18n:untranslated` guesses at
   English left in the code.

## Alternatives considered

- **An i18n library.** Not chosen: `Intl` and a small function cover what the
  app needs.
- **A reload on change.** Not chosen: it could lose a draft or an open form.
- **Showing the whole app anew under another React key.** Not chosen for the
  same reason.
- **One language for the account.** Not chosen: like the theme it belongs to
  one device, and the engine only keeps what each device reported.

## Consequences

- Text that is stored or that the AI reads stays as it was written: names,
  bots' own words, instructions, and error details of other services.
- The engine's titles "New chat" and "General" stay English where they are
  stored and are translated where they show.
- Native menus can be in another language than the app, if one was chosen there.
- On an iPhone, a Mac, Windows and Linux an older app forgets the choice when
  it ends, and then starts in the system's language. A new app build keeps it.
- After going back to an older app version, that app cannot read settings saved
  with a language: the theme, Compact Mode and the list's width start over.
- Not verified on a real iPhone, Android device, Mac or Windows PC, including
  which language their webviews report.

## Open questions

- Whether this ADR is accepted.
