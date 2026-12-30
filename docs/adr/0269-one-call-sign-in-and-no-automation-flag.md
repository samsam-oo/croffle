# 0269 — One-call sign-in and no automation flag

- Status: proposed
- Amended in part by [0336](0336-every-turn-has-the-same-abilities.md)
  (proposed): item 5, `login` in every turn.
- Amended in part by [0279](0279-channel-messages-with-the-apps-permissions.md) (proposed): also in Discord and Slack, without a form.
- Date: 2026-12-29
- Deciders: project owner (details pending review)
- Owner direction, given in chat on 2026-12-29 (summarized from Korean):
  hide the browser's automation flag and add sign-in behavior like
  OpenMausBot (methodology reference only; no code is taken). Everything
  else below is drafted, not decided.
- Supersedes in part [0262](0262-one-desktop-identity-for-the-browser.md)
  (proposed), item 4: only that `navigator.webdriver` stays `true`. Nothing
  else about the browser is disguised.
- Amends in part (all proposed):
  - [0258](0258-direct-secure-fill.md) items 1 and 2: targets can carry a
    role, and a fill can also be submitted;
  - [0261](0261-browser-answers-that-show-the-page.md) items 1 and 2: an
    answer can end with a notice, and `login` takes snapshots with targets
    itself.
- Amended in part by [0272](0272-masked-secrets-and-one-time-codes-in-chat.md) (proposed):
  controls stay visible after a fill, so a CAPTCHA there can be noticed.
- Amended in part by [0284](0284-secure-fill-in-sign-in-frames.md) (proposed):
  items 2 to 4, 6 and 7 also cover fields in a single sign-in frame.
- Extends [0116](0116-the-ai-asks-the-user-with-ask.md) (proposed) by one
  more field on a `single_select`.
- Proposed amendment: [0270](0270-one-approval-per-sign-in-and-cached-login-names.md)
  lets consent for one step cover the next ones for 10 minutes (item 4).

## Context

A sign-in took a bot many calls: search the logins, take a snapshot, choose
targets, name the fields, request, take another snapshot, find and click the
button, and all of it again for the password and the code. Each call is a
chance to go wrong or give up. At a passkey, a CAPTCHA or a refusal a bot
had only general advice, and the user had to find the browser alone.

`navigator.webdriver` was `true`, a value that sites can read to refuse
automated browsers.

**None of this shows that Google sign-in works.** OpenMausBot measured that
Google refused its browser while the flag was visible. No measurement with
the flag off is known here, and its documentation still lists Google as
refusing such browsers. Apps connected through
[Integrations](../../README.md#integrations-composio) remain the way to
Gmail, Calendar and Drive.

## Decision

1. **Flag.** Start each bot's Chromium, in the default browser service and
   on nodes, with `--disable-blink-features=AutomationControlled`.
   `navigator.webdriver` is then `false` in pages and frames. Nothing is
   injected into pages. The rest of 0262 item 4 stands: sites can still tell.
   A bot still doesn't solve or work around a CAPTCHA or a block.
2. **One call.** `/secrets {"op":"login"}` signs in on the page open in the
   default browser. Optional are only `account`
   ([0265](0265-ask-for-the-account-first.md)) and `choose_login`, for every
   step. The engine takes a snapshot, finds the fields, makes one secure
   request, has it submitted, waits and looks again. On the same origin it
   goes on with the next step. It fills each of username, password and code
   at most once per call, so there are at most three steps and no value is
   sent twice.
3. **Fields.** The browser service marks a fill target as `username`,
   `password` or `otp` only where the page is clear about it. Search,
   sign-up, newsletter and reset forms get no role, nor do two fields that
   qualify for the same one. Without a clear role nothing is filled.
4. **Unchanged consent.** Each step is an ordinary secure request with its
   own lookup, grant, trust, Auto rules, card and Vault activity. Consent
   for one step covers no other, except where a
   [trusted login](0260-trusted-sites-for-secure-input.md) or an automatic
   grant already did. The card is titled `Sign in to <host>`, offers no
   saving, says "This fills the fields and submits them. Site scripts can
   read the values immediately.", and its button is **Fill and sign in** or
   **Sign in and trust**. A card that asks `Sign in as …?` shows the same
   note before **Use this account**, which also submits. The device must
   confirm with `"submits":true`. Without that the browser only fills.
5. **Who can call it.** Only the bot in the user's own private direct turn,
   with Computer use on Auto. Manual and scheduled prompts are told to use
   `request`, which stays for unusual forms and separate POSTs.
6. **What submitting may send.** The service clicks the form's first visible
   submit button, or presses Enter once in the last filled field if there is
   none it can use. If the page submits by itself, it doesn't submit again.
   Until it answers, the browser's own form handling may send only a POST
   over HTTPS to the same origin in the same tab. The page's own scripts run
   undisturbed and can send the values anywhere, as after any fill. The
   service answers `submitted` if a POST started or the page took over or
   moved on, else `filled`.
7. **Answer.** `{"status","next"}` in fixed text, then the page if it may be
   shown. `next` says what to do. No status proves sign-in.

   | `status` | Meaning |
   |---|---|
   | `advanced` | No sign-in fields are left |
   | `needs_user` | A page of item 8 |
   | `rejected` | The site asks again for what was just entered |
   | `moved` | Another origin, as often after a sign-in that worked. Nothing was entered there |
   | `filled` | Filled, not submitted |
   | `no_fields` | No clear sign-in fields |
   | `cancelled`, `expired` | The user declined or didn't answer |
   | `failed` | A step failed, its result is unknown, or the page couldn't be read |

8. **Notices.** A browser answer that shows one of these ends with a fixed
   notice from croffle that never quotes the page: Google refusing the
   browser, a passkey or security key step at Google or Microsoft, and a
   waiting reCAPTCHA, hCaptcha or Turnstile check. It names the way on:
   a connected app, the site's other sign-in, or the user.
9. **Take-control card.** An `/ask` `single_select` can have
   `"take_control":true`, not together with `screen`. The card then has
   **Open browser** above its options, which opens the asking bot's default
   browser, never a node's. It gives nobody control and answers nothing: the
   user presses **Take control** there and answers the card afterwards. The
   answer proves nothing, so the bot takes a fresh snapshot. The engine
   refuses such a card outside a private direct chat. Taking control
   [protects the profile](0238-vault-lock-and-browser-approvals.md), so the
   bot couldn't use its browser in that other chat anymore.

## Alternatives considered

- **Only steps driven by the bot, as before.** More flexible, and kept for
  other forms, but the bot has to get every call right.
- **One consent for all steps.** Fewer cards, but the user would approve
  fields and pages that nobody has seen yet.
- **The user's own Chrome.** It may have the sign-ins and passkeys already,
  but would open the user's whole profile to a bot. It stays outside this
  change and was not evaluated further.
- **Injecting a script to change `navigator.webdriver`.** Chromium's own
  option does it without touching pages.
- **Hiding more, such as graphics, fonts or the network address.** Rejected
  for the reasons in 0262.

## Consequences

- A sign-in usually takes one call. Without a trusted or automatic login the
  user still answers a card per step.
- **Sites lose one honest signal.** A site that relies on the flag to refuse
  bots no longer sees it. Others can still tell and may refuse the browser.
- **Existing automatic grants and trusted logins now also submit** when the
  bot calls `login`, where a fill used to wait for the bot's click. Their
  scope doesn't change.
- The guard on submission ends with the answer. A page that calls
  `form.submit()` later, for example after a CAPTCHA, isn't covered, nor is
  such a call into another tab or frame.
- Sites with unusual field names get `no_fields`. The names are matched in
  English and Korean. A page without a form that shows no change within 1 s
  after Enter answers `filled` although it may have signed in.
- If a site takes the user name in an email field and the value isn't a valid
  address, Chromium refuses to submit and `login` answers `filled`. Its
  `next` then suggests clicking the sign-in control, which fails the same way.
- Notices are a heuristic. After a fill the page's controls are hidden, so a
  CAPTCHA on the same document goes unnoticed. A page can draw a fake
  check, which only makes the bot ask the user.
- **Update the engine and the browser service image together**, with the web
  client:
  - an older engine rejects the new snapshot header, so snapshots of pages
    with fill targets fail;
  - an older service names no roles, so `login` answers `no_fields` and the
    bot uses `request`;
  - an older app doesn't confirm the submission, so a step only fills and
    `login` answers `filled`. It shows no **Open browser** button.

  The browser image pinned in the
  [Dokploy template](../../deploy/dokploy/compose.yaml) includes this change
  since `preview-edc130781f`. An earlier image is such an older service.
- If the service is killed while a Chromium runs, the next command starts
  that Chromium again with the same profile. Session cookies and open tabs
  are lost.
- All nine items are implemented, including the refusal of the take-control
  card outside a private direct chat.
- **Tested with engine and service together:** `login` in a private turn, with
  a stored test login on Auto, through the real service and Debian Chromium
  in a container on `linux/amd64`, against a local HTTPS test site:

  | Case | `status` | Login requests sent |
  |---|---|---|
  | Username page, then password page, by script | `advanced` | 1 |
  | Username and password, native POST | `advanced` | 1 |
  | Wrong password, native or by script | `rejected` | 1 each |
  | Redirect to another host | `moved` | 1, none to the new host |
  | GET form | `filled` | 0 |
  | CAPTCHA already on the page | `needs_user` | 0 |
  | CAPTCHA after submitting | `needs_user` | 1 |
  | Redirect to Google's refusal address, on a simulated host | `needs_user` | 1 |

  `navigator.webdriver` was `false` in the page and a frame. The password was
  in no answer, URL or log of the engine or service.
- The app ran only in component tests. The take-control card was also looked
  at in a preview with mocks, at a desktop and a phone size.
- **Not tested end to end:** one-time codes, the card on which the user
  approves a step, live 1Password and Dashlane logins, any real site, Google
  included, a real AI model, `linux/arm64`, and a node's own Chrome. The
  addresses of Google's refusal, passkey and CAPTCHA pages come from public
  reports, not from seeing them.

See [setup](../../README.md#vault-and-secure-forms), the tool contracts of
[`/secrets`](../documents.md#agent-tool-secrets) and
[`/ask`](../documents.md#agent-tool-ask), and
[security limits](../security.md#which-forms-work).

## Open questions

- Whether Google or other large sites accept a sign-in in this browser at
  all.
- Whether bots should be able to use the user's own Chrome, and with what
  consent.
- Whether `login` should work in scheduled prompts with a named saved item.
