/**
 * ESLint flat config for the web app: TypeScript and React rules plus the
 * design-system gate of ADR 0013 (proposed). Every rule is an error; the
 * policy itself lives in lint/design-policy.js and is tested in lint/.
 */
import path from "node:path";

import eslintComments from "@eslint-community/eslint-plugin-eslint-comments";
import js from "@eslint/js";
import betterTailwindcss from "eslint-plugin-better-tailwindcss";
import reactHooks from "eslint-plugin-react-hooks";
import { defineConfig, globalIgnores } from "eslint/config";
import globals from "globals";
import tseslint from "typescript-eslint";

import {
  COMMON_SYNTAX,
  FEATURE_IMPORTS,
  FEATURE_RESTRICTIONS,
  FEATURE_SYNTAX,
  ICON_RESTRICTION,
  SMALL_ICON_RESTRICTION,
  TOKEN_RESTRICTIONS,
  UI_IMPORTS,
  UI_SYNTAX,
} from "./lint/design-policy.js";
import croffle from "./lint/plugin.js";

const SOURCE = ["src/**/*.{ts,tsx}"];
const UI = ["src/ui/**"];

/**
 * Inline style allowlist: CSS custom properties that may be set through the
 * style prop, each with a documented reason. Intentionally empty (ADR 0014).
 * @type {{ property: string, reason: string }[]}
 */
const INLINE_STYLE_ALLOWLIST = [];

/** The workspace grid, with its own inline style allowlist. */
const PANE_COLUMNS = "src/features/shell/PaneColumns.tsx";

/** The floating screen's frame, with its own inline style allowlist. */
const VIEWER_FRAME = "src/features/screen/ViewerFrame.tsx";

/** The buttons under a message, whose icons the owner chose at 14px. */
const MESSAGE_FOOT = "src/features/chat/MessageFoot.tsx";

/**
 * Inline style allowlist of PANE_COLUMNS alone (ADR 0013 item 4): a dynamic
 * numeric width passed through a CSS variable.
 * @type {{ property: string, reason: string }[]}
 */
const PANE_WIDTH_STYLES = [
  {
    property: "--workspace-roster",
    reason:
      "The bot list width the user dragged to, in CSS px, read by workspace-columns.",
  },
  {
    property: "--workspace-screen",
    reason:
      "The width of the docked screen's column, in CSS px, read by workspace-columns.",
  },
];

/**
 * Inline style allowlist of VIEWER_FRAME alone (ADR 0013 item 4): a dynamic
 * width and place passed through CSS variables.
 * @type {{ property: string, reason: string }[]}
 */
const VIEWER_FRAME_STYLES = [
  {
    property: "--screen-preview-width",
    reason:
      "The screen preview width the user resized to, in CSS px, read by screen-float.",
  },
  {
    property: "--screen-offset-x",
    reason:
      "How far from its side edge the user left the screen preview, read by screen-float.",
  },
  {
    property: "--screen-offset-y",
    reason:
      "How far from its top or bottom edge the user left the screen preview, read by screen-float.",
  },
  {
    property: "--screen-dock-width",
    reason:
      "The width of the column beside the chat the screen lies over, in CSS px, read by screen-docked.",
  },
];

export default defineConfig([
  globalIgnores(["dist/", "coverage/", "src/generated/", "node_modules/"]),

  {
    linterOptions: {
      reportUnusedDisableDirectives: "error",
      reportUnusedInlineConfigs: "error",
    },
  },

  js.configs.recommended,
  tseslint.configs.strictTypeChecked,
  tseslint.configs.stylisticTypeChecked,
  {
    languageOptions: {
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    rules: {
      eqeqeq: ["error", "always"],
      "no-console": ["error", { allow: ["warn", "error"] }],
      "@typescript-eslint/consistent-type-imports": "error",
      "@typescript-eslint/no-import-type-side-effects": "error",
    },
  },

  // Directive comments: a disable needs a description and names its rules,
  // only line-scoped disables exist, and the gate counts what they suppress.
  {
    plugins: { "@eslint-community/eslint-comments": eslintComments },
    rules: {
      "@eslint-community/eslint-comments/require-description": [
        "error",
        { ignore: [] },
      ],
      "@eslint-community/eslint-comments/no-unlimited-disable": "error",
      "@eslint-community/eslint-comments/no-use": [
        "error",
        { allow: ["eslint-disable-next-line", "eslint-disable-line"] },
      ],
      "@eslint-community/eslint-comments/no-restricted-disable": [
        "error",
        "@eslint-community/eslint-comments/*",
      ],
      "@eslint-community/eslint-comments/no-duplicate-disable": "error",
      "@eslint-community/eslint-comments/no-aggregating-enable": "error",
      "@eslint-community/eslint-comments/no-unused-enable": "error",
      "@eslint-community/eslint-comments/disable-enable-pair": "error",
    },
  },

  // Build and lint tooling written in JavaScript runs on Node, without types.
  {
    files: ["**/*.{js,mjs,cjs}"],
    extends: [tseslint.configs.disableTypeChecked],
    languageOptions: { globals: globals.node },
  },
  {
    files: ["vite.config.ts"],
    languageOptions: { globals: globals.node },
  },

  // Application source: browser globals, React hooks, design tokens.
  {
    files: SOURCE,
    extends: [
      reactHooks.configs.flat.recommended,
      betterTailwindcss.configs["recommended-error"],
    ],
    languageOptions: { globals: globals.browser },
    settings: {
      "better-tailwindcss": {
        entryPoint: path.join(import.meta.dirname, "src/tokens.css"),
      },
    },
    rules: {
      "react-hooks/exhaustive-deps": "error",
      "react-hooks/incompatible-library": "error",
      "react-hooks/unsupported-syntax": "error",
      // h-8 w-8 must not collapse to size-8: size-* is reserved for icons.
      "better-tailwindcss/enforce-canonical-classes": [
        "error",
        { collapse: false },
      ],
      "better-tailwindcss/no-restricted-classes": [
        "error",
        { restrict: TOKEN_RESTRICTIONS },
      ],
      "no-restricted-syntax": ["error", ...COMMON_SYNTAX],
      "croffle/no-inline-style": ["error", { allow: INLINE_STYLE_ALLOWLIST }],
      "croffle/no-raw-color": "error",
      "croffle/i18n": "error",
      "croffle/icon-size": "error",
      "croffle/interactive-min-height": "error",
    },
    plugins: { croffle },
  },

  // Feature code (everything outside src/ui): no raw form or dialog
  // elements, no primitive imports, no dark: overrides, and Settings screens
  // built only from the Settings* primitives (keyed on their import, so it
  // covers every settings page without a path list).
  {
    files: SOURCE,
    ignores: UI,
    rules: {
      "better-tailwindcss/no-restricted-classes": [
        "error",
        { restrict: [...TOKEN_RESTRICTIONS, ...FEATURE_RESTRICTIONS] },
      ],
      "no-restricted-syntax": ["error", ...COMMON_SYNTAX, ...FEATURE_SYNTAX],
      "no-restricted-imports": ["error", FEATURE_IMPORTS],
      "croffle/settings-structure": "error",
    },
  },

  // Its icons are 14px for a mouse (docs/adr/0398-chat-on-a-phone-and-quiet-activity.md, item 4).
  {
    files: [MESSAGE_FOOT],
    rules: {
      "better-tailwindcss/no-restricted-classes": [
        "error",
        {
          restrict: [...TOKEN_RESTRICTIONS, ...FEATURE_RESTRICTIONS].map(
            (entry) =>
              entry === ICON_RESTRICTION ? SMALL_ICON_RESTRICTION : entry,
          ),
        },
      ],
    },
  },

  // The workspace grid carries the resized bot list width as a CSS variable.
  {
    files: [PANE_COLUMNS],
    rules: {
      "croffle/no-inline-style": ["error", { allow: PANE_WIDTH_STYLES }],
    },
  },

  // The small screen preview carries its resized width and the place the user
  // left it at as CSS variables.
  {
    files: [VIEWER_FRAME],
    rules: {
      "croffle/no-inline-style": ["error", { allow: VIEWER_FRAME_STYLES }],
    },
  },

  // src/ui is exempt from the raw-element and import rules only.
  {
    files: UI,
    rules: {
      "no-restricted-syntax": ["error", ...COMMON_SYNTAX, ...UI_SYNTAX],
      "no-restricted-imports": ["error", UI_IMPORTS],
    },
  },

  // Keeps what is on its way out as it was, its texts included.
  {
    files: ["src/ui/hold.ts"],
    rules: { "croffle/i18n": "off" },
  },
]);
