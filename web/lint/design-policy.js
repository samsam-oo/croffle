/**
 * Design-system lint policy (ADR 0013, proposed). Shared by eslint.config.js
 * and the rule tests so that both use exactly the same patterns.
 *
 * Class patterns are matched by better-tailwindcss/no-restricted-classes
 * against each full class, including variants (`md:hover:p-7`) and the
 * important modifier (`!p-7`, `p-7!`).
 */

/** Radius tokens (`--radius-*`); `rounded-full` is built in. */
export const RADIUS_TOKENS = ["sm", "md", "lg", "xl", "2xl"];

/** Spacing steps of the 4px grid (`--spacing: 0.25rem`). */
export const SPACING_STEPS = [
  "0",
  "0.5",
  "1",
  "2",
  "3",
  "4",
  "5",
  "6",
  "8",
  "10",
  "12",
  "16",
  "20",
  "24",
];

/** `h-11`/`w-11` (44px) is the allowed touch-target exception. */
export const TOUCH_STEP = "11";

export const ICON_SIZES = ["4", "5", "6"];

export const DURATIONS = ["100", "150", "200", "300"];

/** Named tokens defined in src/tokens.css; listed here so static Tailwind utilities with other values fail too. */
export const FONT_VALUES = ["normal", "medium", "semibold", "sans", "mono"];
export const LEADING_TOKENS = ["tight", "snug", "normal"];
export const TRACKING_TOKENS = ["tight", "normal", "wide"];
export const EASE_TOKENS = ["standard", "enter", "exit"];
export const Z_LAYERS = ["base", "sticky", "overlay", "modal", "toast"];

/** Default Tailwind palette names; the palette is reset in tokens.css. */
const PALETTE = [
  "red",
  "orange",
  "amber",
  "yellow",
  "lime",
  "green",
  "emerald",
  "teal",
  "cyan",
  "sky",
  "blue",
  "indigo",
  "violet",
  "purple",
  "fuchsia",
  "pink",
  "rose",
  "slate",
  "gray",
  "zinc",
  "neutral",
  "stone",
  "mauve",
  "olive",
  "mist",
  "taupe",
];

const escape = (/** @type {string} */ value) => value.replaceAll(".", "\\.");
const oneOf = (/** @type {string[]} */ values) =>
  `(?:${values.map(escape).join("|")})`;

/** Optional variant prefix (`md:`, `hover:`, `md:hover:`) and important modifier. */
const VARIANTS = "(?:.*:)?!?";
const IMPORTANT = "!?";

/** Wraps a utility pattern so it matches a full class with any variants. */
const cls = (/** @type {string} */ utility) =>
  `^${VARIANTS}${utility}${IMPORTANT}$`;

/** `<utility>-<value>` where the value is anything except the allowed values. */
const valueNotIn = (
  /** @type {string} */ utility,
  /** @type {string} */ allowed,
) => cls(`${utility}-(?!(?:${allowed})${IMPORTANT}$).+`);

const STEPS = oneOf(SPACING_STEPS);
const FRACTION = "\\d+\\/\\d+";

/** Spacing utilities (`p`, `m`, `gap`, `space`, `inset` families and other spacing-scale offsets). */
const MARGIN = "-?(?:m[xytrblse]?|mb[se])";
const SPACING = `-?(?:p[xytrblse]?|pb[se]|gap(?:-[xy])?|inset(?:-(?:[xyse]|b[se]))?|top|right|bottom|left|start|end|scroll-[mp][xytrblse]?|scroll-[mp]b[se]|translate(?:-[xyz])?|indent)`;
const SPACE_BETWEEN = "-?space-[xy]";

/** Size utilities: steps, fractions, full, screen, min, max (ADR 0013). */
const SIZE_VALUES = `${STEPS}|${FRACTION}|full|screen|min|max`;
const SIZE = "(?:min-|max-)?w|max-h|(?:min-|max-)(?:inline|block)|basis";
/** Bare `inline-*`/`block-*` sizes; `inline-flex` and friends are display utilities. */
const LOGICAL_SIZE = "(?:inline|block)";
const DISPLAY_VALUES = "flex|grid|block|table";

/** `h-11`/`min-h-11` only under the `pointer-coarse:` variant (touch targets). */
const TOUCH_HEIGHT = "(?:min-)?h";

/** @param {string[]} sizes */
const iconRestriction = (sizes) => ({
  pattern: cls(`size-(?!${oneOf(sizes)}${IMPORTANT}$).+`),
  message: `"$0": size-* is for icons only (size-${sizes.join(", size-")}); use h-* and w-*.`,
});

export const ICON_RESTRICTION = iconRestriction(ICON_SIZES);

/** In its place where 14px icons are allowed too (eslint.config.js). */
export const SMALL_ICON_RESTRICTION = iconRestriction(["3.5", ...ICON_SIZES]);

/**
 * @typedef {{ pattern: string, message: string }} Restriction
 * @type {Restriction[]}
 */
export const TOKEN_RESTRICTIONS = [
  {
    pattern: "^.*[\\[\\]()].*$",
    message:
      '"$0": arbitrary values, properties, and variants are not allowed; add a token in tokens.css.',
  },
  {
    pattern: "^(?:.*:)?!.*$|^.*!$",
    message: '"$0": the important (!) modifier is not allowed.',
  },
  {
    pattern: valueNotIn(MARGIN, `${STEPS}|auto`),
    message: `"$0": margins must use the 4px grid steps ${SPACING_STEPS.join(", ")} or auto.`,
  },
  {
    // inset-shadow-* and inset-ring-* are not spacing; the shadow and ring rules cover them.
    // `[a-z]{1,2}-` keeps `gap-x-2` from being read as `gap` with the value `x-2`.
    pattern: valueNotIn(
      SPACING,
      `${STEPS}|[a-z]{1,2}-.*|shadow(?:-.*)?|ring(?:-.*)?`,
    ),
    message: `"$0": spacing must use the 4px grid steps ${SPACING_STEPS.join(", ")}.`,
  },
  {
    pattern: valueNotIn(SPACE_BETWEEN, `${STEPS}|reverse`),
    message: `"$0": spacing must use the 4px grid steps ${SPACING_STEPS.join(", ")}.`,
  },
  {
    pattern: `^(?!(?:.*:)?pointer-coarse:)${VARIANTS}${TOUCH_HEIGHT}-${TOUCH_STEP}${IMPORTANT}$`,
    message: `"$0": the ${TOUCH_STEP} (44px) touch height is only allowed as pointer-coarse:h-${TOUCH_STEP} or pointer-coarse:min-h-${TOUCH_STEP}.`,
  },
  {
    pattern: valueNotIn(TOUCH_HEIGHT, `${SIZE_VALUES}|${TOUCH_STEP}`),
    message: `"$0": heights must use the spacing steps, fractions, full, screen, min, or max (and ${TOUCH_STEP} for touch).`,
  },
  {
    pattern: valueNotIn(`(?:${SIZE})`, SIZE_VALUES),
    message:
      '"$0": sizes must use the spacing steps, fractions, full, screen, min, or max.',
  },
  {
    pattern: valueNotIn(LOGICAL_SIZE, `${SIZE_VALUES}|${DISPLAY_VALUES}`),
    message:
      '"$0": sizes must use the spacing steps, fractions, full, screen, min, or max.',
  },
  ICON_RESTRICTION,
  {
    pattern: cls(`-?[a-z]+(?:-[a-z]+)*-${oneOf(PALETTE)}-\\d+(?:\\/\\S+)?`),
    message:
      '"$0": the default palette is not available; use a semantic color token.',
  },
  {
    pattern: cls("[a-z]+(?:-[a-z]+)*-(?:black|white)(?:\\/\\S+)?"),
    message:
      '"$0": black and white are not tokens; use a semantic color token.',
  },
  {
    pattern: cls("text-(?:[4-9]xl|2xs|xxs)(?:\\/\\S+)?"),
    message:
      '"$0": font sizes are text-xs, text-sm, text-base, text-lg, text-xl, text-2xl, text-3xl.',
  },
  {
    pattern: cls("text-(?:xs|sm|base|lg|[1-3]?xl)\\/\\S+"),
    message:
      '"$0": line height comes from the size token or a leading-* token.',
  },
  {
    pattern: valueNotIn("font", FONT_VALUES.join("|")),
    message: `"$0": fonts are font-${FONT_VALUES.join(", font-")}.`,
  },
  {
    pattern: valueNotIn("leading", LEADING_TOKENS.join("|")),
    message: `"$0": line height must use a token: leading-${LEADING_TOKENS.join(", leading-")}.`,
  },
  {
    pattern: valueNotIn("tracking", TRACKING_TOKENS.join("|")),
    message: `"$0": letter spacing must use a token: tracking-${TRACKING_TOKENS.join(", tracking-")}.`,
  },
  {
    pattern: cls("-tracking-.+"),
    message: '"$0": negative letter spacing is not a token.',
  },
  {
    pattern: cls(
      `rounded(?:-(?:[setrbl]|ss|se|ee|es|tl|tr|br|bl))?(?:-(?!(?:${[...RADIUS_TOKENS, "full"].join("|")})!?$)[^-\\s!]+)?`,
    ),
    message: `"$0": radius must be rounded-${RADIUS_TOKENS.join(", rounded-")}, or rounded-full.`,
  },
  {
    pattern: cls(
      "(?:border|divide)(?:-(?:[xysetrbl]|b[se]))?-(?:(?!0!?$)\\d+|px)",
    ),
    message: '"$0": borders are 1px (border) or removed (border-0).',
  },
  {
    // Bare ring/outline are 1px; the focus ring is exactly 2px.
    pattern: `^${VARIANTS}(?!(?:inset-ring|ring|ring-offset|outline|outline-offset)-2${IMPORTANT}$)-?(?:inset-ring|ring|ring-offset|outline|outline-offset)(?:-(?:\\d+|px))?${IMPORTANT}$`,
    message:
      '"$0": ring and outline widths and offsets are 2 (the 2px focus ring).',
  },
  {
    pattern: cls("shadow(?:-(?:2xs|xs|lg|xl|2xl|inner))?"),
    message: '"$0": shadows are shadow-none, shadow-sm, or shadow-md.',
  },
  {
    pattern: cls(
      "(?:inset-shadow|drop-shadow|text-shadow)(?:-(?!none!?$)\\S+)?",
    ),
    message: '"$0": only shadow-none, shadow-sm, and shadow-md are allowed.',
  },
  {
    pattern: valueNotIn("-?z", Z_LAYERS.join("|")),
    message: `"$0": use a named z-index layer: z-${Z_LAYERS.join(", z-")}.`,
  },
  {
    pattern: cls(`-z-.+`),
    message: `"$0": use a named z-index layer: z-${Z_LAYERS.join(", z-")}.`,
  },
  {
    pattern: "^(?:.*:)?(?:max-|min-)?2xl:.*$",
    message: '"$0": breakpoints are sm, md, lg, and xl only.',
  },
  {
    pattern: valueNotIn("(?:duration|delay)", oneOf(DURATIONS)),
    message: `"$0": durations are ${DURATIONS.join(", ")} ms.`,
  },
  {
    pattern: valueNotIn("ease", EASE_TOKENS.join("|")),
    message: `"$0": use a named easing token: ease-${EASE_TOKENS.join(", ease-")}.`,
  },
];

/** Feature code only: dark mode is a token swap, no `dark:` overrides. */
export const FEATURE_RESTRICTIONS = [
  {
    pattern: "^(?:.*:)?dark:.*$",
    message:
      '"$0": dark: overrides are only allowed in src/ui; dark mode is a token swap.',
  },
];

/** Raw elements that feature code must take from src/ui instead. */
export const RAW_ELEMENTS = ["button", "input", "select", "textarea", "dialog"];

/** ui components with a minimum height that feature code must not override. */
export const INTERACTIVE_UI_COMPONENTS = ["Button", "Input"];

/**
 * Module specifiers restricted outside src/ui, as regular expressions. `/` is
 * written as `\x2F` so the sources also work inside esquery selectors.
 */
export const RESTRICTED_MODULES = [
  {
    regex:
      "^(?:@radix-ui\\x2F|radix-ui$|@base-ui-components\\x2F|@base-ui\\x2F|@headlessui\\x2F|@ark-ui\\x2F|@react-aria\\x2F|react-aria(?:-components)?$|@floating-ui\\x2F|vaul$|cmdk$)",
    message:
      "Primitive libraries are only imported inside src/ui; use the ui component.",
  },
  {
    regex: "^(?:clsx|classnames|tailwind-merge)(?:\\x2F|$)",
    message: "Compose classes with cn from the ui index.",
  },
  {
    regex: "(?:^|\\x2F)ui\\x2F(?!index(?:\\.tsx?)?$).+",
    message: "Import ui components from the ui index, not from its files.",
  },
];

/** Module specifiers restricted inside src/ui. */
export const UI_RESTRICTED_MODULES = [
  {
    regex: "(?:^|\\x2F)features(?:\\x2F|$)",
    message: "src/ui must not depend on feature code.",
  },
];

/**
 * no-restricted-syntax entries for dynamic `import()` and `require()`, which
 * no-restricted-imports does not see.
 * @param {{ regex: string, message: string }[]} modules
 */
const dynamicImportSyntax = (modules) =>
  modules.map(({ regex, message }) => ({
    selector: `:matches(ImportExpression[source.value=/${regex}/], CallExpression[callee.name='require'][arguments.0.value=/${regex}/])`,
    message,
  }));

const rawElementPattern = `/^(?:${RAW_ELEMENTS.join("|")})$/`;
const heightClass = "/(?:^|\\s)(?:\\S*:)?!?(?:min-h|max-h|h|size)-\\S/";

/**
 * no-restricted-syntax entries for every source file (src/ui included).
 * @type {{ selector: string, message: string }[]}
 */
export const COMMON_SYNTAX = [
  {
    selector:
      "JSXAttribute[name.name=/^(?:className|class)$/] > JSXExpressionContainer > :not(Literal, TemplateLiteral[expressions.length=0], CallExpression[callee.name='cn'], JSXEmptyExpression)",
    message:
      "className takes a static string or cn(...); compose classes only through cn() or cva.",
  },
  {
    selector:
      "CallExpression[callee.name=/^(?:cn|cva)$/] :matches(TemplateLiteral[expressions.length>0], BinaryExpression[operator='+'])",
    message:
      "Do not build class names dynamically; pass whole class strings to cn() or cva.",
  },
  {
    selector: "JSXAttribute[name.name='dangerouslySetInnerHTML']",
    message: "dangerouslySetInnerHTML is not allowed.",
  },
  {
    selector: "JSXOpeningElement[name.name='style']",
    message:
      "<style> elements are not allowed; styles come from tokens.css and token classes.",
  },
  {
    // SVG geometry (<rect width>, ...) is exempt; element and icon sizes are not.
    selector: `:matches(JSXAttribute[name.name='size'], JSXOpeningElement:matches([name.name=/^(?:svg|img|canvas|video|iframe|embed|object)$/], [name.name=/^[A-Z]/], [name.type='JSXMemberExpression']) > JSXAttribute[name.name=/^(?:width|height)$/]):matches([value.type='Literal'][value.value=/^\\d/], [value.expression.type='Literal'][value.expression.raw=/^\\d/])`,
    message:
      "Numeric size props are not allowed; size icons and elements with token classes (size-4, size-5, size-6, h-*, w-*).",
  },
];

/**
 * no-restricted-syntax entries for feature code only (outside src/ui).
 * @type {{ selector: string, message: string }[]}
 */
export const FEATURE_SYNTAX = [
  {
    selector: `JSXOpeningElement[name.name=${rawElementPattern}]`,
    message:
      "Raw form and dialog elements are only allowed in src/ui; use the ui component.",
  },
  {
    selector: `CallExpression:matches([callee.name='createElement'], [callee.property.name='createElement'])[arguments.0.value=${rawElementPattern}]`,
    message:
      "Raw form and dialog elements are only allowed in src/ui; use the ui component.",
  },
  {
    selector: `JSXOpeningElement[name.name=/^(?:${INTERACTIVE_UI_COMPONENTS.join("|")})$/] > JSXAttribute[name.name='className'] :matches(Literal[value=${heightClass}], TemplateElement[value.raw=${heightClass}])`,
    message: `Do not override the height of ${INTERACTIVE_UI_COMPONENTS.join(" or ")}; the minimum heights (min-h-8, pointer-coarse:min-h-11) come from src/ui.`,
  },
  ...dynamicImportSyntax(RESTRICTED_MODULES),
];

/** Module restrictions (no-restricted-imports options) for feature code. */
export const FEATURE_IMPORTS = { patterns: RESTRICTED_MODULES };

/** Module restrictions for src/ui. */
export const UI_IMPORTS = { patterns: UI_RESTRICTED_MODULES };

/** no-restricted-syntax entries for src/ui only. */
export const UI_SYNTAX = dynamicImportSyntax(UI_RESTRICTED_MODULES);
