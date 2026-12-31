// RuleTester tests for the local croffle rules, including the options and
// edge cases that the integration tests in eslint-config.test.js do not reach.
import assert from "node:assert/strict";
import { test } from "node:test";

import { RuleTester } from "eslint";

import plugin from "./plugin.js";

const ruleTester = new RuleTester({
  languageOptions: {
    ecmaVersion: "latest",
    sourceType: "module",
    parserOptions: { ecmaFeatures: { jsx: true } },
  },
});

const {
  "icon-size": iconSize,
  "interactive-min-height": interactiveMinHeight,
  "no-inline-style": noInlineStyle,
  "no-raw-color": noRawColor,
} = plugin.rules ?? {};

if (!iconSize || !interactiveMinHeight || !noInlineStyle || !noRawColor) {
  throw new Error("croffle rules missing");
}

test("croffle/no-inline-style", () => {
  const allow = [
    { property: "--screen-width", reason: "remote screen canvas width" },
  ];
  ruleTester.run("no-inline-style", noInlineStyle, {
    valid: [
      { code: "<div className='flex' />" },
      {
        code: "<div style={{ '--screen-width': width }} />",
        options: [{ allow }],
      },
    ],
    invalid: [
      {
        code: "<div style={{ color: 'red' }} />",
        errors: [{ messageId: "inlineStyle" }],
      },
      {
        code: "<div style={styles} />",
        errors: [{ messageId: "inlineStyle" }],
      },
      {
        code: "<div style='color: red' />",
        errors: [{ messageId: "inlineStyle" }],
      },
      {
        code: "<div {...{ style: { color: 'red' } }} />",
        errors: [{ messageId: "inlineStyle" }],
      },
      {
        code: "<div style={{ '--screen-width': width }} />",
        errors: [{ messageId: "inlineStyle" }],
      },
      {
        code: "<div style={{ '--screen-height': height }} />",
        options: [{ allow }],
        errors: [{ messageId: "notAllowlisted" }],
      },
      {
        code: "<div style={{ '--screen-width': '10px' }} />",
        options: [{ allow }],
        errors: [{ messageId: "staticValue" }],
      },
      {
        code: "<div style={{ ...base }} />",
        options: [{ allow }],
        errors: [{ messageId: "inlineStyle" }],
      },
      {
        code: "<div style={styles} />",
        options: [{ allow }],
        errors: [{ messageId: "inlineStyle" }],
      },
    ],
  });
});

test("croffle/no-inline-style rejects allowlist entries without a reason or with a plain property", () => {
  for (const entry of [
    { property: "--screen-width" },
    { property: "width", reason: "layout" },
  ]) {
    assert.throws(
      () =>
        ruleTester.run("no-inline-style", noInlineStyle, {
          valid: [{ code: "<div />", options: [{ allow: [entry] }] }],
          invalid: [],
        }),
      /Options|schema|should|must/i,
    );
  }
});

test("croffle/no-raw-color", () => {
  ruleTester.run("no-raw-color", noRawColor, {
    valid: [
      { code: "const label = 'Issue 12';" },
      { code: "<a href='#add'>Add</a>" },
      { code: "<label htmlFor='#bad' />" },
      { code: "const classes = 'bg-primary text-foreground';" },
      { code: "const id = 'abc#def';" },
    ],
    invalid: [
      {
        code: "const c = '#fff';",
        errors: [{ messageId: "rawColor", data: { color: "#fff" } }],
      },
      { code: "const c = '#FFFFFF80';", errors: [{ messageId: "rawColor" }] },
      { code: "const c = 'text-[#0af]';", errors: [{ messageId: "rawColor" }] },
      { code: "const c = 'rgb(0 0 0)';", errors: [{ messageId: "rawColor" }] },
      {
        code: "const c = 'RGBA(0,0,0,0.5)';",
        errors: [{ messageId: "rawColor" }],
      },
      {
        code: "const c = 'hsl(0 0% 0%)';",
        errors: [{ messageId: "rawColor" }],
      },
      {
        code: "const c = 'oklch(0.5 0.1 200)';",
        errors: [{ messageId: "rawColor" }],
      },
      {
        code: "const c = 'color-mix(in oklab, red, blue)';",
        errors: [{ messageId: "rawColor" }],
      },
      {
        code: "const c = `hsl(${h} 50% 50%)`;",
        errors: [{ messageId: "rawColor" }],
      },
      { code: "<svg fill='#000' />", errors: [{ messageId: "rawColor" }] },
    ],
  });
});

test("croffle/icon-size", () => {
  ruleTester.run("icon-size", iconSize, {
    valid: [
      {
        code: "import { Plus } from 'lucide-react';\n<Plus className='size-4' />",
      },
      {
        code: "import { Plus } from 'lucide-react';\n<Plus className='size-3.5 pointer-coarse:size-4' />",
      },
      {
        code: "import { Plus } from 'lucide-react';\n<Plus className={cn('size-5', on && 'text-primary')} />",
      },
      {
        code: "import * as Icons from 'lucide-react';\n<Icons.Plus className='size-6' />",
      },
      {
        code: "import { Plus } from 'other-icons';\n<Plus className='h-8 w-8' />",
      },
      { code: "<div className='h-8 w-8' />" },
    ],
    invalid: [
      {
        code: "import { Plus } from 'lucide-react';\n<Plus className='h-8 w-8' />",
        errors: [
          { messageId: "missingSize" },
          { messageId: "widthHeight" },
          { messageId: "widthHeight" },
        ],
      },
      {
        code: "import { Plus } from 'lucide-react';\n<Plus className='size-4 w-4' />",
        errors: [{ messageId: "widthHeight" }],
      },
      {
        code: "import { Plus } from 'lucide-react';\n<Plus />",
        errors: [{ messageId: "missingSize" }],
      },
      {
        code: "import { Plus } from 'lucide-react';\n<Plus className='size-3' />",
        errors: [{ messageId: "missingSize" }],
      },
      {
        code: "import { Plus } from 'lucide-react';\n<Plus className='size-8' />",
        errors: [{ messageId: "missingSize" }],
      },
      {
        code: "import { Plus } from 'lucide-react';\n<Plus size={iconSize} className='size-4' />",
        errors: [{ messageId: "sizeProp" }],
      },
      {
        code: "import { Plus as Add } from 'lucide-react';\n<Add width='24' height='24' className='size-6' />",
        errors: [{ messageId: "sizeProp" }, { messageId: "sizeProp" }],
      },
      {
        code: "import * as Icons from 'lucide-react';\n<Icons.Plus className='min-h-4 size-4' />",
        errors: [{ messageId: "widthHeight" }],
      },
      {
        code: "import { Plus } from 'lucide-react';\nconst classes = 'h-4 w-4';\n<Plus className={cn(classes)} />",
        errors: [
          { messageId: "missingSize" },
          { messageId: "widthHeight" },
          { messageId: "widthHeight" },
        ],
      },
    ],
  });
});

test("croffle/interactive-min-height", () => {
  const base = "min-h-8 pointer-coarse:min-h-11";
  ruleTester.run("interactive-min-height", interactiveMinHeight, {
    valid: [
      { code: `<button className='${base}' />` },
      {
        code: `<input className={cn('${base}', invalid && 'border-destructive')} />`,
      },
      { code: "<textarea className='min-h-20 pointer-coarse:min-h-24' />" },
      { code: "<button className='h-8 pointer-coarse:h-11' />" },
      { code: "<input type='hidden' />" },
      {
        code: `const variants = cva('${base}', { variants: { size: { icon: 'h-8 w-8 pointer-coarse:h-11' } } });\n<button className={cn(variants({ size }), className)} />`,
      },
      { code: "<div className='h-2' />" },
    ],
    invalid: [
      { code: "<button />", errors: [{ messageId: "missing" }] },
      {
        code: "<select className='min-h-8' />",
        errors: [{ messageId: "missing" }],
      },
      {
        code: "<input className='pointer-coarse:min-h-11' />",
        errors: [{ messageId: "missing" }],
      },
      {
        code: "<textarea className='md:min-h-8 pointer-coarse:min-h-11' />",
        errors: [{ messageId: "missing" }],
      },
      {
        code: `<button className='${base} h-6' />`,
        errors: [{ messageId: "tooSmall" }],
      },
      {
        code: `<button className='${base} sm:max-h-4' />`,
        errors: [{ messageId: "tooSmall" }],
      },
      {
        code: "<button className='min-h-8 pointer-coarse:min-h-10' />",
        errors: [{ messageId: "missing" }, { messageId: "tooSmall" }],
      },
      {
        code: `<button className='${base} size-4' />`,
        errors: [{ messageId: "tooSmall" }],
      },
      {
        code: `const variants = cva('${base}', { variants: { size: { xs: 'h-6' } } });\n<button className={cn(variants({ size }))} />`,
        errors: [{ messageId: "tooSmall" }],
      },
      {
        code: "<button className={className} />",
        errors: [{ messageId: "missing" }],
      },
    ],
  });
});
