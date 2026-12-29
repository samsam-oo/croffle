# 0013 — Design system

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner
- Note: the visual direction, the tweakcn usage and the layout reference were
  decided by the project owner on 2026-12-19. The ESLint plugin, the token
  scales, and the lint rules were decided by the assistant on the owner's
  explicit delegation (owner-delegated, 2026-12-19). The base stack and the
  ADR as a whole stay proposed until the owner accepts it. Milestone M1
  implemented the decided rules (see
  [M1 implementation status](#m1-implementation-status)); implementation is
  not acceptance.
- Note (2026-12-20): the project owner replaced the visual direction. The
  proposed [0024](0024-tonal-chat-app-design.md) supersedes owner decision
  1 (Grok Bot-like light theme with thin lines, Linear-like dark theme
  with thin borders and a dense layout), owner-delegated item 7, and the
  sentence "A thin-border look is preferred." in the token table: regions
  are now separated by background tone, without decorative borders, in a
  chat-app layout. 0024 also adds tonal color roles and the radius steps
  `xl` 16px and `2xl` 24px. The rest of this ADR stands; the text below
  is unchanged and keeps the 2026-12-19 direction as history.
- Note (2026-12-20): the proposed
  [0026](0026-settings-window-and-autosave.md) adds named utilities for
  the Settings window, rail, and rows, and a lint rule for Settings
  pages. The scales and rules here are unchanged.
- Note (2026-12-29): the proposed
  [0268](0268-smooth-following-pane-slides-and-exits.md) amends only the
  motion row of the token table: following a reply and phone pane slides
  run from scripts with constants of their own. The duration and easing
  tokens and reduced motion stand.
- Note (2026-12-29): the proposed
  [0300](0300-calm-floating-chat-layout.md) amends the typography row
  (Pretendard draws Korean letters beside Geist) and the 2px focus ring
  (1px around the message field). The scales and rules stand.

## Context

The client app is a single React + Vite codebase served by the engine and
wrapped in a Tauri v2 shell (see [0005](0005-client-app-and-ui-stack.md)).
That ADR fixes the framework and build tool but not the UI component library,
the theming approach, or how visual consistency is kept.

The project owner wants the design system to be **enforced by real ESLint
rules**, not kept consistent by hand-tuning individual screens, by review, or
by a written convention. Spacing, sizing, colors, radii, and typography must
be forced onto the design tokens, so that a violation fails lint and therefore
fails the quality gate and CI. The setup must let the look change without
rewriting components.

The visual direction, the tweakcn usage, and the layout reference were decided
by the project owner on 2026-12-19. On the same day the owner delegated the
remaining undecided items (the ESLint plugin, the token scales, and the lint
rules) to the assistant, which decided them. The ADR as a whole is still a
**proposal pending acceptance by the project owner**. Milestone M1
implemented the tokens, the `ui/` components, and the lint gate; see
[M1 implementation status](#m1-implementation-status).

## Decision

### Owner decisions (2026-12-19)

Decided by the project owner on 2026-12-19:

1. **Visual direction.** There are two themes, each only a **token set over
   the same layout**; switching between them must not require changing
   components or layout.
   - **Light theme (main):** a Grok Bot-like color feel: off-white
     background, black accents, thin lines.
   - **Dark theme:** a Linear-like feel: dark background, low-contrast
     panels, thin borders, small pill tabs, a dense layout.
2. **tweakcn.** [tweakcn](https://github.com/jnsahaj/tweakcn), a shadcn theme
   editor, is used **once**, only to generate the initial token set. It is
   not a runtime or build dependency.
3. **Layout reference.** The layout is taken as a reference for structure
   only; no assets are copied, and no mockups or screenshots are kept in the
   repository. The structure is:
   - a bot roster on the left;
   - the chat in the center;
   - a panel on the right for the bot's screen, with three levels: status,
     preview, and takeover;
   - a routines list. Its position in the layout is not decided.

### Owner-delegated decisions (2026-12-19)

On 2026-12-19 the project owner delegated the remaining undecided items to the
assistant and asked for them to be confirmed. The assistant decided them on
that explicit delegation; their provenance is **owner-delegated,
2026-12-19**. They are decided, but the ADR's status stays `proposed` until
the owner accepts the ADR as a whole. Nothing here is installed or tested.

1. **ESLint plugin.** `eslint-plugin-better-tailwindcss` with its
   `recommended-error` config (every rule reports as an error), with
   `entryPoint` set to the token CSS file. `eslint-plugin-tailwindcss` is not
   used. ESLint core `no-restricted-syntax` and `no-restricted-imports`, plus
   small local rules, cover the rest. None of this is installed or tested
   yet: the first implementation task must prove that each rule actually
   fails on a bad sample, with a rule test per rule.
2. **Token scales.** App code uses only these:

   | Area | Decision |
   |---|---|
   | Spacing (`p`, `m`, `gap`, `space`, `inset`) | 4px base grid, `--spacing: 0.25rem`. Allowed steps 0, 0.5, 1, 2, 3, 4, 5, 6, 8, 10, 12, 16, 20, 24 (= 0, 2, 4, 8, 12, 16, 20, 24, 32, 40, 48, 64, 80, 96 px). Everything else (7, 9, 11, 13 and up outside the list, any arbitrary value) fails, via a `no-restricted-classes` regex. |
   | Typography | Geist (sans) and Geist Mono. Sizes only `text-xs` 12, `text-sm` 13, `text-base` 14, `text-lg` 16, `text-xl` 20, `text-2xl` 24, `text-3xl` 32 px, mapped to tokens (a dense app scale). Weights only 400/500/600 (`font-normal`, `font-medium`, `font-semibold`). Line height and letter spacing from tokens only. |
   | Radius | Tokens `sm` 6 px, `md` 8 px, `lg` 12 px, plus `rounded-full` for pills and avatars. No `rounded-[..]`, no other steps. |
   | Color | Semantic tokens only: background, foreground, card, muted, border, primary, accent, destructive, success, warning, and the bot-state colors idle, thinking, working, waiting, blocked, done. The default palette is reset with `--color-*: initial`, so palette classes such as `bg-red-500` do not exist. No raw hex, `rgb()`, or `hsl()` in TSX. |
   | Borders and shadows | Border width 1px only (the focus ring is 2px, via the ring token). Shadows only `none`, `sm`, `md`. A thin-border look is preferred. |
   | Sizes | `w`/`h` from the spacing scale, fractions, `full`, `screen`, `min`, `max` only. Icon sizes only `size-4`, `size-5`, `size-6` (16, 20, 24 px). Interactive elements have a minimum height of `h-8` on desktop and `h-11` on touch. |
   | z-index | Named layer tokens only: base, sticky, overlay, modal, toast. No `z-[..]`, no raw numbers. |
   | Breakpoints | Default `sm`, `md`, `lg`, `xl` only. No `min-[..]` or `max-[..]` arbitrary variants. |
   | Motion | Duration tokens 100, 150, 200, 300 ms and named easing tokens. `prefers-reduced-motion` is respected. |
   | Dark mode | The `.dark` class swaps token values. Feature code must not use `dark:` color overrides; `dark:` is allowed only inside `ui/` and the token file. |

   `h-11` (44 px) is not in the spacing step list; it is an explicit allowed
   exception for touch targets.
3. **Other class rules.** No `!` important modifier. Classes are composed
   only through `cn()` or `cva`. The canonical class order is enforced.
4. **Local rules.**
   - Raw `<button>`, `<input>`, `<select>`, `<textarea>`, and `<dialog>`
     elements are forbidden in feature code (allowed inside `ui/`).
   - Radix and other primitive imports are allowed only inside `ui/`.
   - The inline `style` prop is forbidden, except for a documented allowlist
     of dynamic numeric values (for example the remote-screen canvas size)
     passed through CSS variables.
5. **Escape hatch.** Disabling a design rule with `eslint-disable` requires a
   description (`eslint-comments/require-description` or an equivalent), and
   the CI gate counts the disables. Blanket file-level disables are not
   allowed.
6. **Scope.** The rules apply to the web app source. The `ui/` package is
   exempt only from the raw-element and import rules, never from the token
   rules.
7. **Visual direction.** The visual direction recorded under the owner
   decisions above stays as is.

### Still proposed

Proposed, pending the owner's acceptance of this ADR as a whole:

- The UI design system is **shadcn/ui** on **Tailwind CSS v4**, on top of the
  React + Vite stack from [0005](0005-client-app-and-ui-stack.md).
- Design tokens (colors, spacing, sizing, radii, typography) are defined as
  **CSS variables**. App code uses token classes only.
- The design system is enforced by **ESLint rules that fail lint**, not by a
  convention. A violation fails the design-system gate, and therefore the
  quality gate and CI.
- **Optional stylelint** for the token CSS file only: token naming, and no
  stray hard-coded values outside the tokens file. Whether stylelint is used,
  and with which rules, is not decided. The M1 default is not to use it
  ([0014](0014-m1-workspace-and-tooling.md)).
- The owner-delegated decisions above take effect when the owner accepts this
  ADR as a whole.

### Enforcement

Implemented in M1 as described under
[M1 implementation status](#m1-implementation-status):

1. ESLint runs with `eslint-plugin-better-tailwindcss` (`recommended-error`),
   the ESLint core restricted-syntax and restricted-imports rules, and the
   local rules decided above. A violation fails the design-system gate, the
   quality gate, and CI.
2. Each design rule has a rule test that proves it fails on a bad sample.
3. Design-rule `eslint-disable` comments need a description, and the CI gate
   counts them.

The same design-system gate runs in the root quality runner and in CI, and is
listed in [quality.md](../quality.md) as `lint:design`.

### M1 implementation status

Implemented on 2026-12-19 for milestone M1. The M1 defaults (no stylelint,
empty inline `style` allowlist, zero disable budget, routines not placed,
light theme at startup with a session-only toggle) are recorded in
[0014](0014-m1-workspace-and-tooling.md).

- **Tokens.** `web/src/tokens.css` is the Tailwind entry point and the only
  token file. It resets the default theme (`--*: initial`,
  `--color-*: initial`) and defines the decided scales, the semantic and
  bot-state colors, named z-layer and motion tokens, Geist fonts (bundled
  with `@fontsource-variable`), reduced-motion handling, and a `.dark` token
  swap.
- **tweakcn seed.** The initial tokens were seeded once from tweakcn's public
  "vercel" preset (`https://tweakcn.com/r/themes/vercel.json`, a shadcn
  registry item fetched on 2026-12-19; tweakcn is Apache-2.0, the preset
  holds only OKLCH values). It is not vendored and is not a runtime or build
  dependency. Kept: the neutral role structure and names, Geist and Geist
  Mono, `--spacing: 0.25rem`, the 8 px base radius. Changed: an off-white
  light background, an ink (not pure black) primary, softer borders, a
  Linear-like low-contrast dark theme instead of pure black, quieter shadows,
  radius 6/8/12 px. Added: success, warning, overlay, the bot-state colors,
  the dense type scale, and line-height, letter-spacing, easing, and z-layer
  tokens. Dropped: chart, sidebar, popover, serif, and extra shadow and
  tracking steps.
- **Components.** `web/src/ui/` exports `Button`, `Input`, `Card`, `Badge`,
  `Dialog` (Radix), and `cn`. M4 adds `Textarea` and `Checkbox` under the
  same token and control-height rules. Because the engine's content
  security policy refuses injected `<style>` elements, the dialog scrim is
  a plain element and `tokens.css` locks page scrolling while a dialog is
  open, instead of Radix's scroll lock. The token scales and lint rules
  are unchanged.
- **Lint configuration.** `web/eslint.config.js` applies
  `better-tailwindcss` `recommended-error` with `entryPoint` set to
  `src/tokens.css`, `enforce-canonical-classes` without collapsing `h-*`
  and `w-*` into `size-*`, and `no-restricted-classes` patterns from
  `web/lint/design-policy.js` that match whole classes including variants and
  the `!` modifier. `no-restricted-syntax` allows `className` only as a
  static string or `cn()`, and forbids dynamic class building in
  `cn`/`cva`, `dangerouslySetInnerHTML`, `<style>`, and numeric size props.
  Feature code (outside `src/ui/`) additionally may not use raw `button`,
  `input`, `select`, `textarea`, or `dialog` elements (also through
  `createElement`), height classes on `Button`/`Input`, or imports of Radix
  and other primitives, `clsx`, `tailwind-merge`, or deep `ui/` paths;
  `src/ui/` may not import feature code.
- **Local rules** (`web/lint/plugin.js`): `croffle/no-inline-style` (the
  `style` prop, with an empty allowlist), `croffle/no-raw-color` (hex and CSS
  color functions in TypeScript), `croffle/icon-size` (`lucide-react` icons
  only `size-4`/`5`/`6`), and `croffle/interactive-min-height` (raw controls
  in `src/ui/` carry `min-h-8` and `pointer-coarse:min-h-11`).
- **Disables.** `eslint-comments` rules require a description, forbid
  blanket, block, and file-level disables and inline configuration (only
  `eslint-disable-next-line` and `eslint-disable-line`), and unused disables
  are errors. The gate script `web/lint/design-gate.js` lints every file,
  fails on any error or warning, and counts every suppressed problem against
  a budget of zero.
- **Rule tests.** `web/lint/*.test.js` lint bad and valid samples with the
  real configuration and assert the exact rule IDs, separately for feature
  code and `src/ui/`. They include the required negative cases `p-7`,
  `p-[13px]`, `text-[#fff]`, `bg-red-500`, a raw `<button>` in feature code,
  a hex color in TSX, and a Radix import outside `ui/`, plus spacing
  violations under variants.
- **Commands.** `pnpm lint:design` runs the gate; `pnpm test:design` runs
  the rule tests (`node --test`). Both also run inside `pnpm quality`
  ([quality.md](../quality.md#gate-commands)). This document does not record
  a run; see [quality.md](../quality.md#reporting-rule).

Interpretations beyond the wording above, made while implementing: margins
also allow `auto`; `border-0` is allowed; `h-11` and `min-h-11` are allowed
only under `pointer-coarse:`; ring and outline widths and offsets are exactly
2; the duration allowlist also restricts `delay-*`; the z-index, easing,
line-height, letter-spacing, and font allowlists mirror the token names.

Not enforced, or not verified, in M1:

- `tokens.css` and other CSS (including `@apply`) are not linted, because
  stylelint is not used.
- `prefers-reduced-motion` is handled by a media query in `tokens.css`; no
  rule checks it.
- Icons that are not imported directly from `lucide-react` (for example
  passed as props) escape `croffle/icon-size`.
- Buttons rendered by Radix components (for example the dialog close and
  trigger) are not covered by `croffle/interactive-min-height`.
- `better-tailwindcss` lints only class strings in `class`, `className`,
  `classes`, `styles`, `cn()`, and `cva()`; class strings stored elsewhere
  are not linted.
- `croffle/no-raw-color` can report literal text that looks like a hex
  color (for example `"#123"`).

### Tooling verification (2026-12-19)

Verified from the sources linked here, on 2026-12-19. These checks informed
the plugin decision above. `eslint-plugin-tailwindcss` is not used; its
entry is kept as a historical comparison.

- **`eslint-plugin-better-tailwindcss`**
  ([README](https://github.com/schoero/eslint-plugin-better-tailwindcss),
  [npm](https://www.npmjs.com/package/eslint-plugin-better-tailwindcss)):
  - Latest release v4.12.0, published 2026-12-08 (npm registry and
    [GitHub releases](https://github.com/schoero/eslint-plugin-better-tailwindcss/releases));
    v4.11.0 on 2026-11-09 and v4.10.0 on 2026-10-19. Commits on `main` on
    2026-12-08. The repository is not archived.
  - The README rule table marks Tailwind v3 (`tw3`) and v4 (`tw4`) support
    per rule. Rules that exist and are marked `tw4`:
    `enforce-consistent-class-order`, `no-duplicate-classes`,
    `no-conflicting-classes` (v4 only), `no-unknown-classes`,
    `no-restricted-classes`, `enforce-canonical-classes` (v4 only).
  - There is no dedicated "no arbitrary values" rule. The
    [`no-restricted-classes`](https://github.com/schoero/eslint-plugin-better-tailwindcss/blob/main/docs/rules/no-restricted-classes.md)
    documentation shows a regex pattern that forbids arbitrary values such as
    `text-[#fff]`.
  - The v4 CSS-first config is read through the `entryPoint` setting, the
    path to the CSS entry file
    ([settings](https://github.com/schoero/eslint-plugin-better-tailwindcss/blob/main/docs/settings/settings.md));
    `tailwindConfig` is for v3-style JS configs.
  - Stylistic rules report as warnings by default; a `recommended-error`
    config reports every rule as an error.
- **`eslint-plugin-tailwindcss`** (not used; comparison only)
  ([README at v4.4.0](https://github.com/francoismassart/eslint-plugin-tailwindcss/blob/v4.4.0/README.md),
  [npm](https://www.npmjs.com/package/eslint-plugin-tailwindcss)):
  - Latest release v4.4.0, published 2026-08-21
    ([releases](https://github.com/francoismassart/eslint-plugin-tailwindcss/releases));
    a 4.4.1 beta was published on 2026-08-24. The last commit on the default
    branch (`v4`) is from 2026-08-21, so there has been no release or
    default-branch commit for about four months. The repository is not
    archived.
  - The v4.4.0 README says "Made for Tailwind CSS v4" and that Tailwind v3
    users should stay on `3.x`. Rules listed: `classnames-order`,
    `no-arbitrary-value`, `no-contradicting-classname`,
    `no-custom-classname`, `enforces-canonical-classname`,
    `enforces-shorthand`, `no-unnecessary-arbitrary-value`,
    `enforces-negative-arbitrary-values`, `important-modifier-suffix`.
    No duplicate-class rule is listed.
  - The v4 CSS-first config is read through the mandatory `cssConfigPath`
    setting, which must point to a `.css` file.
- **ESLint core:**
  [`no-restricted-imports`](https://eslint.org/docs/latest/rules/no-restricted-imports)
  ("Disallow specified modules when loaded by `import`", supports patterns)
  and [`no-restricted-syntax`](https://eslint.org/docs/latest/rules/no-restricted-syntax)
  ("Disallow specified syntax", using AST selectors) exist.
- **`@eslint-community/eslint-plugin-eslint-comments`**
  ([npm](https://www.npmjs.com/package/@eslint-community/eslint-plugin-eslint-comments)):
  latest release v4.8.1, published 2026-09-12. The rule
  [`require-description`](https://github.com/eslint-community/eslint-plugin-eslint-comments/blob/main/docs/rules/require-description.md)
  exists, full name `@eslint-community/eslint-comments/require-description`;
  it reports directive comments, including `eslint-disable`, that have no
  `-- description`.
- **Tailwind v4 theme:** a default theme namespace can be removed with
  `--color-*: initial`, and the whole default theme with `--*: initial`
  ([theme docs](https://tailwindcss.com/docs/theme)). Spacing utilities such
  as `p-<number>` compile to `calc(var(--spacing) * <number>)`
  ([padding docs](https://tailwindcss.com/docs/padding)).
- **Tailwind v4 theme namespaces** (the
  [namespace table](https://tailwindcss.com/docs/theme#theme-variable-namespaces),
  docs v4.3) used by the decided tokens: `--color-*` (colors), `--font-*`
  (font family), `--text-*` (font size), `--font-weight-*` (font weight),
  `--leading-*` (line height), `--tracking-*` (letter spacing), `--spacing-*`
  (spacing and sizing), `--radius-*` (border radius), `--shadow-*` (box
  shadow), `--breakpoint-*` (responsive variants), and `--ease-*` (transition
  timing function).
- **No z-index or duration namespace.** The namespace table has no entry for
  z-index or transition duration. `z-<number>` compiles to
  `z-index: <number>` ([z-index docs](https://tailwindcss.com/docs/z-index))
  and `duration-<number>` to `transition-duration: <number>ms`
  ([transition-duration docs](https://tailwindcss.com/docs/transition-duration)).
  Implementation note: the named z-layer tokens need custom `@utility` or
  `@theme` work, and the duration tokens need either that or a lint
  restriction to the allowed `duration-<number>` values. This is an
  implementation detail, not a new decision.

Not verified, or ambiguous, at the time of this tooling check (before M1;
M1 results are under [M1 implementation status](#m1-implementation-status)):

- (Comparison only.) `eslint-plugin-tailwindcss` still has an old `master`
  branch whose README says v4 development is "ongoing" with only partial beta
  support, while the default `v4` branch and the v4.4.0 README say it is made
  for v4. Neither plugin was installed or tried against this stack, so v4
  support is documented, not tested.
- Whether `no-unknown-classes` rejects default Tailwind classes (for example
  `bg-red-500`) once the default theme namespaces are reset to `initial` is
  expected but not tested.
- Limiting spacing to the decided steps is **not** covered by unknown-class
  rules alone: in v4 any `p-<number>` is a valid class. The decided
  `no-restricted-classes` regex is not tested.
- Whether `no-restricted-syntax` selectors are enough for raw hex/`rgb()`/
  `hsl()` literals, the inline `style` rule, and the raw-element rule, or
  which of these need small local rules, is not tested.
- How the CI gate counts `eslint-disable` comments is not designed.
- No stylelint rule set for the token file was checked.

## Alternatives considered

- Hand-tuned styling kept consistent by review or by a written convention:
  rejected by the project owner, who wants violations to fail lint.
- Other component libraries or styling approaches: none recorded; not
  evaluated in depth.
- Warm cream/caramel style: considered, not chosen.
- `eslint-plugin-tailwindcss`: considered, not chosen (owner-delegated,
  2026-12-19). In the comparison above it listed no duplicate-class rule and
  had no release since 2026-08-21.
- Spacing scales other than the 4px grid with the listed steps: not chosen
  (owner-delegated, 2026-12-19).

## Consequences

- The light and dark themes are token sets over the same layout; changing the
  look means editing tokens, not components or layout.
- tweakcn adds no runtime or build dependency; it is used once, for the
  initial token set only.
- App code loses the freedom to use one-off values; any needed value must
  first become a token or a shared `ui/` component. Dark mode is a token
  swap, not `dark:` overrides in feature code.
- A design-system violation fails lint, the quality gate, and CI
  ([quality.md](../quality.md)). Every rule needs a rule test that proves it
  fails on a bad sample, and every disable needs a description and is counted.
- The raw-element, import, and inline `style` rules need ESLint core
  restricted-syntax/imports rules or small local rules, which then have to be
  written and tested. The named z-layer and duration tokens need extra theme
  or lint work, because Tailwind v4 has no theme namespace for them.
- M1 implements the rules, the gate, and `lint:design`, but the ADR stays
  proposed; the owner may still change or reject any of it.

## Open questions

- How the light and dark themes relate to the Liquid Glass CSS approximation
  in [0005](0005-client-app-and-ui-stack.md).
- Acceptance of this ADR as a whole by the project owner, including the stack,
  the lint enforcement, and the owner-delegated decisions. Tracked in
  [CONTEXT.md](../../CONTEXT.md).
