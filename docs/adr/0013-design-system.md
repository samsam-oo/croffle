# 0013 — Design system

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner
- Note: the visual direction, the tweakcn usage and the layout reference were
  decided by the project owner on 2026-12-19; the remaining parts are
  proposed.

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
by the project owner on 2026-12-19. The rest of this ADR is a **proposal
pending acceptance by the project owner**. Nothing described here is
implemented: there is no app code, component library, theme, ESLint
configuration, quality runner, or CI.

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

### Proposed

Proposed, not accepted:

- The UI design system is **shadcn/ui** on **Tailwind CSS v4**, on top of the
  React + Vite stack from [0005](0005-client-app-and-ui-stack.md).
- Design tokens (colors, spacing, sizing, radii, typography) are defined as
  **CSS variables**. App code uses token classes only.
- The design system is enforced by **ESLint rules that fail lint**, not by a
  convention. A violation fails the design-system gate, and therefore the
  quality gate and CI.

### Planned enforcement

All of this is proposed; the tooling notes below record what was checked on
2026-12-19 and what was not.

1. **ESLint with a Tailwind plugin.** Candidates are
   `eslint-plugin-better-tailwindcss` and `eslint-plugin-tailwindcss`. Both
   currently advertise Tailwind v4 support and read the v4 CSS-first config
   from a CSS entry file; see the tooling verification below. The plugin is
   not chosen.
2. **Rules on Tailwind classes:**
   - no arbitrary values such as `p-[13px]`, `text-[#fff]`, or `w-[..]`;
   - only spacing, size, radius, color, and font classes that exist in the
     token scale (unknown classes fail);
   - no conflicting classes and no duplicate classes;
   - a canonical class order;
   - spacing limited to the agreed scale (for example a 4px grid).
3. **Rules on TSX outside class strings:** no raw hex, `rgb()`, or `hsl()`
   color values, and no inline `style` colors or spacing.
4. **Custom local ESLint rules** where a plugin cannot do it, for example:
   - UI primitives may be imported only from the shared `ui/` package;
   - no raw `<button>` or `<input>` elements in feature code.

   ESLint core `no-restricted-imports` and `no-restricted-syntax` are
   candidates for some of these (see below); anything they cannot express
   becomes a custom local rule.
5. **Optional stylelint** for the token CSS file only: token naming, and no
   stray hard-coded values outside the tokens file. Whether stylelint is used,
   and with which rules, is not decided.

The same design-system gate runs in the root quality runner and in CI, and is
listed in [quality.md](../quality.md) under the planned command name
`lint:design`. That command does not exist yet.

### Tooling verification (2026-12-19)

Verified from the sources linked here, on 2026-12-19:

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
- **`eslint-plugin-tailwindcss`**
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
- **Tailwind v4 theme:** a default theme namespace can be removed with
  `--color-*: initial`, and the whole default theme with `--*: initial`
  ([theme docs](https://tailwindcss.com/docs/theme)). Spacing utilities such
  as `p-<number>` compile to `calc(var(--spacing) * <number>)`
  ([padding docs](https://tailwindcss.com/docs/padding)).

Not verified, or ambiguous:

- `eslint-plugin-tailwindcss` still has an old `master` branch whose README
  says v4 development is "ongoing" with only partial beta support, while the
  default `v4` branch and the v4.4.0 README say it is made for v4. The `v4`
  branch is taken as current. Neither plugin was installed or tried against
  this stack, so v4 support is documented, not tested.
- Whether `no-unknown-classes` or `no-custom-classname` reject default
  Tailwind classes (for example `bg-red-500`) once the default theme
  namespaces are reset to `initial` is expected but not tested.
- Limiting spacing to an agreed scale is **not** covered by unknown-class
  rules alone: in v4 any `p-<number>` is a valid class. A candidate is a
  `no-restricted-classes` pattern or a custom local rule; not tested.
- Whether `no-restricted-syntax` selectors are enough for raw hex/`rgb()`/
  `hsl()` literals, inline `style` values, and raw `<button>`/`<input>`
  elements, or whether custom local rules are needed, is not tested.
- No stylelint rule set for the token file was checked.

## Alternatives considered

- Hand-tuned styling kept consistent by review or by a written convention:
  rejected by the project owner, who wants violations to fail lint.
- Other component libraries or styling approaches: none recorded; not
  evaluated in depth.
- Warm cream/caramel style: considered, not chosen.

## Consequences

- The light and dark themes are token sets over the same layout; changing the
  look means editing tokens, not components or layout.
- tweakcn adds no runtime or build dependency; it is used once, for the
  initial token set only.
- App code loses the freedom to use one-off values; any needed value must
  first become a token or a shared `ui/` component.
- A design-system violation fails lint, the quality gate, and CI
  ([quality.md](../quality.md)).
- Some checks (the spacing scale, raw elements, imports outside `ui/`) may
  need custom local ESLint rules, which then have to be written and tested.
- Nothing is implemented. The rules, the gate, and the `lint:design` command
  do not exist until code lands and the owner accepts this ADR.

## Open questions

- **ESLint plugin:** `eslint-plugin-better-tailwindcss` or
  `eslint-plugin-tailwindcss`.
- **Spacing scale:** a 4px grid or another scale, and which steps are allowed.
- How the light and dark themes relate to the Liquid Glass CSS approximation
  in [0005](0005-client-app-and-ui-stack.md).
- Acceptance of the proposed parts of this ADR (the stack and the lint
  enforcement) by the project owner. Tracked in
  [CONTEXT.md](../../CONTEXT.md).
