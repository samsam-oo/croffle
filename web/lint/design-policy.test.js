// Unit tests for the no-restricted-classes patterns themselves: each pattern
// must reject the wrong class in every variant and important form, and keep
// the token classes allowed. The ESLint wiring is tested in eslint-config.test.js.
import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { FEATURE_RESTRICTIONS, TOKEN_RESTRICTIONS } from "./design-policy.js";

/**
 * Mirrors better-tailwindcss/no-restricted-classes: `className.match(pattern)`.
 * @param {string} className
 * @param {{ pattern: string }[]} restrictions
 */
const restricted = (className, restrictions = TOKEN_RESTRICTIONS) =>
  restrictions.some(({ pattern }) => className.match(pattern) !== null);

/** @param {string} className */
const forms = (className) => [
  className,
  `md:${className}`,
  `hover:${className}`,
  `md:hover:${className}`,
  `!${className}`,
  `${className}!`,
  `md:${className}!`,
];

/**
 * @type {Record<string, { rejected: string[], allowed: string[] }>}
 */
const CATEGORIES = {
  spacing: {
    rejected: [
      "p-7",
      "p-9",
      "p-11",
      "p-13",
      "p-28",
      "p-1.5",
      "p-2.5",
      "p-px",
      "px-7",
      "pt-9",
      "ps-7",
      "pbs-7",
      "m-7",
      "-m-7",
      "mx-9",
      "-mt-7",
      "me-11",
      "m-px",
      "gap-7",
      "gap-x-9",
      "space-x-7",
      "-space-y-9",
      "inset-7",
      "inset-x-9",
      "inset-1/3",
      "inset-full",
      "inset-auto",
      "top-7",
      "-top-9",
      "top-1/2",
      "left-full",
      "start-7",
      "translate-x-7",
      "translate-x-1/2",
      "-translate-y-full",
      "scroll-mt-7",
      "scroll-px-9",
      "indent-7",
    ],
    allowed: [
      "p-0",
      "p-0.5",
      "p-1",
      "p-2",
      "p-3",
      "p-4",
      "p-5",
      "p-6",
      "p-8",
      "p-10",
      "p-12",
      "p-16",
      "p-20",
      "p-24",
      "px-4",
      "-mt-2",
      "mx-auto",
      "m-auto",
      "gap-x-2",
      "space-y-4",
      "space-x-reverse",
      "inset-0",
      "-top-0.5",
      "translate-y-1",
      "scroll-mt-4",
      "inset-shadow-none",
      "inset-ring-2",
    ],
  },
  sizes: {
    rejected: [
      "h-7",
      "w-9",
      "w-11",
      "min-w-11",
      "h-28",
      "w-px",
      "w-auto",
      "h-auto",
      "h-fit",
      "w-fit",
      "w-none",
      "max-w-none",
      "max-h-none",
      "h-dvh",
      "w-svw",
      "h-lh",
      "max-w-md",
      "max-w-2xl",
      "max-w-prose",
      "max-w-screen-lg",
      "w-xs",
      "basis-auto",
      "basis-7",
      "inline-7",
      "min-inline-9",
      "max-block-auto",
      "size-8",
      "size-2",
      "size-full",
      "size-11",
      "h-11",
      "min-h-11",
      "md:h-11",
    ],
    allowed: [
      "h-8",
      "w-8",
      "h-2",
      "w-2",
      "w-12",
      "min-h-8",
      "min-w-0",
      "min-h-0",
      "w-1/2",
      "h-2/3",
      "max-w-1/3",
      "w-full",
      "h-screen",
      "min-h-screen",
      "w-min",
      "w-max",
      "max-h-full",
      "basis-1/2",
      "inline-flex",
      "inline-block",
      "inline-grid",
      "size-4",
      "size-5",
      "size-6",
      "pointer-coarse:h-11",
      "pointer-coarse:min-h-11",
      "md:pointer-coarse:min-h-11",
    ],
  },
  arbitrary: {
    rejected: [
      "p-[13px]",
      "text-[#fff]",
      "bg-[url(/x.png)]",
      "[mask-type:alpha]",
      "p-(--gap)",
      "z-[5]",
      "rounded-[3px]",
      "data-[state=open]:flex",
      "min-[400px]:flex",
      "max-[600px]:hidden",
      "[&>*]:p-2",
      "has-[input]:flex",
    ],
    allowed: [
      "state-open:flex",
      "aria-invalid:border-destructive",
      "group-hover:flex",
    ],
  },
  important: {
    rejected: ["!flex", "flex!", "hover:!flex", "md:flex!"],
    allowed: ["flex"],
  },
  color: {
    rejected: [
      "bg-red-500",
      "text-blue-600/50",
      "border-zinc-200",
      "ring-slate-400",
      "fill-gray-900",
      "from-emerald-50",
      "bg-white",
      "text-black",
      "bg-black/50",
    ],
    allowed: [
      "bg-background",
      "text-foreground",
      "bg-primary/88",
      "border-border",
      "text-muted-foreground",
      "bg-working",
      "bg-transparent",
      "text-current",
      "bg-sidebar",
      "bg-surface",
      "bg-surface-raised",
      "bg-surface-sunken",
      "bg-bubble-self",
      "bg-bubble-other",
      "bg-input",
    ],
  },
  layout: {
    rejected: [
      "max-w-3xl",
      "w-dvw",
      "pb-safe",
      "pb-[env(safe-area-inset-bottom)]",
    ],
    allowed: ["app-viewport", "safe-bottom", "thread-width"],
  },
  typography: {
    rejected: [
      "text-4xl",
      "text-9xl",
      "text-sm/6",
      "text-base/tight",
      "font-bold",
      "font-light",
      "font-thin",
      "font-black",
      "font-extrabold",
      "font-serif",
      "font-stretch-condensed",
      "leading-6",
      "leading-none",
      "leading-loose",
      "leading-px",
      "tracking-wider",
      "tracking-tighter",
      "-tracking-tight",
    ],
    allowed: [
      "text-xs",
      "text-sm",
      "text-base",
      "text-lg",
      "text-xl",
      "text-2xl",
      "text-3xl",
      "font-normal",
      "font-medium",
      "font-semibold",
      "font-sans",
      "font-mono",
      "leading-tight",
      "leading-snug",
      "leading-normal",
      "tracking-tight",
      "tracking-normal",
      "tracking-wide",
      "text-center",
      "text-ellipsis",
    ],
  },
  radius: {
    rejected: [
      "rounded",
      "rounded-3xl",
      "rounded-4xl",
      "rounded-xs",
      "rounded-none",
      "rounded-t",
      "rounded-t-3xl",
      "rounded-tl-xs",
    ],
    allowed: [
      "rounded-sm",
      "rounded-md",
      "rounded-lg",
      "rounded-xl",
      "rounded-2xl",
      "rounded-full",
      "rounded-t-md",
      "rounded-tl-lg",
      "rounded-s-sm",
      "rounded-b-2xl",
      "rounded-tr-xl",
    ],
  },
  borders: {
    rejected: [
      "border-2",
      "border-4",
      "border-x-2",
      "border-t-8",
      "border-px",
      "divide-y-2",
    ],
    allowed: [
      "border",
      "border-t",
      "border-0",
      "border-b-0",
      "divide-y",
      "border-border",
      "border-dashed",
    ],
  },
  focusRing: {
    rejected: [
      "ring",
      "ring-1",
      "ring-4",
      "ring-0",
      "outline",
      "outline-1",
      "outline-4",
      "outline-offset-4",
      "ring-offset-1",
      "inset-ring",
    ],
    allowed: [
      "ring-2",
      "outline-2",
      "outline-offset-2",
      "ring-offset-2",
      "outline-ring",
      "ring-ring",
      "outline-none",
      "outline-hidden",
    ],
  },
  shadows: {
    rejected: [
      "shadow",
      "shadow-lg",
      "shadow-xl",
      "shadow-2xl",
      "shadow-xs",
      "shadow-inner",
      "drop-shadow-md",
      "drop-shadow",
      "text-shadow-sm",
      "inset-shadow-sm",
    ],
    allowed: [
      "shadow-none",
      "shadow-sm",
      "shadow-md",
      "drop-shadow-none",
      "shadow-border",
    ],
  },
  zIndex: {
    rejected: ["z-10", "z-50", "z-auto", "-z-10", "z-0", "-z-base"],
    allowed: ["z-base", "z-sticky", "z-overlay", "z-modal", "z-toast"],
  },
  breakpoints: {
    rejected: ["2xl:flex", "max-2xl:flex", "md:2xl:p-2"],
    allowed: ["sm:flex", "md:flex", "lg:flex", "xl:flex", "max-md:hidden"],
  },
  motion: {
    rejected: [
      "duration-75",
      "duration-500",
      "duration-1000",
      "duration-initial",
      "delay-75",
      "delay-700",
      "ease-linear",
      "ease-in",
      "ease-out",
      "ease-in-out",
    ],
    allowed: [
      "duration-100",
      "duration-150",
      "duration-200",
      "duration-300",
      "delay-150",
      "ease-standard",
      "ease-enter",
      "ease-exit",
      "motion-safe:animate-fade-in",
    ],
  },
};

describe("token class patterns", () => {
  for (const [category, { rejected, allowed }] of Object.entries(CATEGORIES)) {
    test(`${category}: rejects wrong classes in every variant and important form`, () => {
      for (const className of rejected) {
        for (const form of forms(className)) {
          assert.ok(restricted(form), `${form} must be restricted`);
        }
      }
    });

    test(`${category}: allows the token classes with variants`, () => {
      for (const className of allowed) {
        for (const form of [
          className,
          `md:${className}`,
          `hover:${className}`,
          `sm:focus-visible:${className}`,
        ]) {
          assert.ok(!restricted(form), `${form} must be allowed`);
        }
      }
    });
  }

  test("the touch height is only allowed under pointer-coarse:", () => {
    for (const className of [
      "h-11",
      "min-h-11",
      "md:h-11",
      "hover:min-h-11",
      "sm:hover:h-11!",
    ]) {
      assert.ok(restricted(className), `${className} must be restricted`);
    }
    for (const className of [
      "pointer-coarse:h-11",
      "pointer-coarse:min-h-11",
      "md:pointer-coarse:h-11",
      "pointer-coarse:md:min-h-11",
    ]) {
      assert.ok(!restricted(className), `${className} must be allowed`);
    }
    for (const className of [
      "pointer-coarse:w-11",
      "pointer-coarse:min-w-11",
      "pointer-coarse:max-h-11",
      "pointer-coarse:size-11",
    ]) {
      assert.ok(restricted(className), `${className} must be restricted`);
    }
  });
});

describe("feature-only class patterns", () => {
  test("dark: overrides are rejected in feature code in every position", () => {
    for (const className of [
      "dark:bg-background",
      "md:dark:text-foreground",
      "dark:hover:bg-accent",
      "dark:!flex",
    ]) {
      assert.ok(
        restricted(className, FEATURE_RESTRICTIONS),
        `${className} must be restricted in feature code`,
      );
      assert.ok(
        !restricted(className.replace("!", ""), TOKEN_RESTRICTIONS),
        `${className} is allowed by the token rules`,
      );
    }
  });

  test("other variants stay allowed", () => {
    for (const className of [
      "hover:bg-accent",
      "md:flex",
      "state-open:animate-fade-in",
    ]) {
      assert.ok(
        !restricted(className, FEATURE_RESTRICTIONS),
        `${className} must be allowed`,
      );
    }
  });
});
