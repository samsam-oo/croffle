# 0013 — Design system

- Status: proposed
- Date: 2026-12-19
- Deciders: project owner

## Context

The client app is a single React + Vite codebase served by the engine and
wrapped in a Tauri v2 shell (see [0005](0005-client-app-and-ui-stack.md)).
That ADR fixes the framework and build tool but not the UI component library,
the theming approach, or how visual consistency is kept.

The project owner wants the design system to be **enforced by linting**, not
kept consistent by hand-tuning individual screens or by review alone. The
visual direction is not chosen yet, so the setup must let the look change
without rewriting components.

This whole ADR is a **proposal pending acceptance by the project owner**.
Nothing described here is implemented: there is no app code, component
library, lint configuration, quality runner, or CI.

## Decision

Proposed, not accepted:

- The UI design system is **shadcn/ui** on **Tailwind CSS v4**, on top of the
  React + Vite stack from [0005](0005-client-app-and-ui-stack.md).
- Design tokens (colors, spacing, radii, and similar) are defined as **CSS
  variables**. App code uses token classes only.
- The visual direction is **open**. Candidates are:
  - an off-white "paper" style similar to Grok Bot,
  - a warm cream/caramel style,
  - a dark style.

  Each candidate is only a **token set over the same layout**; choosing or
  switching a direction must not require changing components.
- The design system is enforced by **lint rules**. Planned rules:
  1. No hard-coded colors (hex, `rgb()`, and similar) and no Tailwind
     arbitrary values such as `text-[#fff]` or `p-[13px]` in app code; only
     token classes are allowed.
  2. UI is built only from the shared `ui/` components.
  3. Tailwind class-order and no-conflicting-classes rules through stylelint
     and/or ESLint. A candidate plugin is `eslint-plugin-better-tailwindcss`;
     its Tailwind v4 support has not been verified.
  4. The same design-system lint gate runs in the root quality runner and in
     CI, and is listed in [quality.md](../quality.md).

## Alternatives considered

- Hand-tuned styling kept consistent by review only: not preferred by the
  project owner, who wants the rules enforced by linting.
- Other component libraries or styling approaches: none recorded; not
  evaluated in depth.

## Consequences

- If accepted, changing the look means editing tokens, not components.
- App code loses the freedom to use one-off values; any needed value must
  first become a token or a shared `ui/` component.
- The lint rules must be able to detect hard-coded colors, arbitrary values,
  and UI built outside `ui/`; whether available tooling can do all of this
  with Tailwind v4 is unverified.
- Nothing is implemented. The rules, the gate, and its commands do not exist
  until code lands and the owner accepts this ADR.

## Open questions

- **Lint tooling:** which stylelint/ESLint rules and plugins implement the
  planned rules, and whether `eslint-plugin-better-tailwindcss` supports
  Tailwind v4.
- **Visual direction:** off-white paper, cream/caramel, or dark.
- **tweakcn:** whether to use tweakcn (a shadcn theme editor) only as a
  one-time token generator.
- How the chosen direction relates to the Liquid Glass CSS approximation in
  [0005](0005-client-app-and-ui-stack.md).
- Acceptance of this ADR by the project owner. Tracked in
  [CONTEXT.md](../../CONTEXT.md).
