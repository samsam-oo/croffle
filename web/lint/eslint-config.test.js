// Integration tests against the real web/eslint.config.js: every decided
// design category, every local and plugin rule, the src/ui versus feature
// scopes, directive-comment restrictions, and the general TypeScript rules.
// Each bad sample asserts the exact set of rule ids it must fail with.
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import path from "node:path";
import { describe, test } from "node:test";

import betterTailwindcss from "eslint-plugin-better-tailwindcss";

import { evaluateGate, SUPPRESSION_BUDGET } from "./design-gate.js";
import {
  eslint,
  lintSample,
  ruleIds,
  SAMPLE_PATHS,
  WEB_DIR,
  withClasses,
} from "./harness.js";

const RESTRICTED = "better-tailwindcss/no-restricted-classes";
const UNKNOWN = "better-tailwindcss/no-unknown-classes";
const SYNTAX = "no-restricted-syntax";
const IMPORTS = "no-restricted-imports";

/**
 * @typedef {{ name: string, code: string, expected: string[], scopes?: ("feature" | "ui" | "featureTs")[] }} Case
 */

/**
 * @param {Case[]} cases
 */
function runCases(cases) {
  for (const { name, code, expected, scopes = ["feature", "ui"] } of cases) {
    for (const scope of scopes) {
      test(`${scope}: ${name}`, async () => {
        const result = await lintSample(scope, code);
        assert.deepEqual(
          ruleIds(result),
          [...expected].sort(),
          result.messages
            .map((message) => `${String(message.ruleId)}: ${message.message}`)
            .join("\n"),
        );
      });
    }
  }
}

describe("token rules apply to feature code and src/ui alike", () => {
  runCases([
    {
      name: "valid token classes pass",
      code: withClasses("flex h-8 w-1/2 gap-2 rounded-md bg-card p-4"),
      expected: [],
    },
    ...[
      "bg-sidebar",
      "bg-surface",
      "bg-surface-raised",
      "bg-surface-sunken",
      "bg-bubble-self",
      "bg-bubble-other",
      "bg-input",
      "rounded-xl",
      "rounded-2xl",
      "app-viewport",
      "safe-bottom",
      "thread-width",
    ].map((className) => ({
      name: `${className} is a known token class`,
      code: withClasses(className),
      expected: [],
    })),
    {
      name: "p-7 (spacing off the grid)",
      code: withClasses("p-7"),
      expected: [RESTRICTED],
    },
    {
      name: "md:hover:p-7 (spacing with variants)",
      code: withClasses("md:hover:p-7"),
      expected: [RESTRICTED],
    },
    {
      name: "-mt-9 (negative spacing)",
      code: withClasses("-mt-9"),
      expected: [RESTRICTED],
    },
    {
      name: "inset-1/3 (fractions only for sizes)",
      code: withClasses("inset-1/3"),
      expected: [RESTRICTED],
    },
    {
      name: "p-[13px] (arbitrary value)",
      code: withClasses("p-[13px]"),
      expected: [RESTRICTED],
    },
    {
      name: "text-[#fff] (arbitrary raw color)",
      code: withClasses("text-[#fff]"),
      expected: [RESTRICTED, "croffle/no-raw-color"],
    },
    {
      name: "data-[state=open]:flex (arbitrary variant)",
      code: withClasses("data-[state=open]:flex"),
      expected: [RESTRICTED, "better-tailwindcss/enforce-canonical-classes"],
    },
    {
      name: "bg-red-500 (default palette)",
      code: withClasses("bg-red-500"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "text-white (no black or white token)",
      code: withClasses("text-white"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "!flex (important modifier)",
      code: withClasses("!flex"),
      expected: [RESTRICTED, "better-tailwindcss/enforce-canonical-classes"],
    },
    {
      name: "text-5xl (font size outside the scale)",
      code: withClasses("text-5xl"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "font-bold (weight outside 400/500/600)",
      code: withClasses("font-bold"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "leading-6 (line height not a token)",
      code: withClasses("leading-6"),
      expected: [RESTRICTED],
    },
    {
      name: "tracking-wider (letter spacing not a token)",
      code: withClasses("tracking-wider"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "rounded-3xl (radius outside sm/md/lg/xl/2xl/full)",
      code: withClasses("rounded-3xl"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "rounded-none (radius outside sm/md/lg/xl/2xl/full)",
      code: withClasses("rounded-none"),
      expected: [RESTRICTED],
    },
    {
      name: "border-2 (border width)",
      code: withClasses("border-2"),
      expected: [RESTRICTED],
    },
    {
      name: "ring-1 (focus ring is 2px)",
      code: withClasses("ring-1"),
      expected: [RESTRICTED],
    },
    {
      name: "shadow-lg (shadow outside none/sm/md)",
      code: withClasses("shadow-lg"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "h-7 (size off the grid)",
      code: withClasses("h-7"),
      expected: [RESTRICTED],
    },
    {
      name: "w-auto (size keyword outside the ADR list)",
      code: withClasses("w-auto"),
      expected: [RESTRICTED],
    },
    {
      name: "max-w-2xl (named container)",
      code: withClasses("max-w-2xl"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "h-11 without pointer-coarse:",
      code: withClasses("h-11"),
      expected: [RESTRICTED],
    },
    {
      name: "w-11 (touch exception is height only)",
      code: withClasses("w-11"),
      expected: [RESTRICTED],
    },
    {
      name: "size-8 (size-* is for icons)",
      code: withClasses("size-8"),
      expected: [RESTRICTED],
    },
    {
      name: "z-10 (z-index layer)",
      code: withClasses("z-10"),
      expected: [RESTRICTED],
    },
    {
      name: "2xl:flex (breakpoint)",
      code: withClasses("2xl:flex"),
      expected: [RESTRICTED, UNKNOWN],
    },
    {
      name: "duration-500 (motion)",
      code: withClasses("duration-500"),
      expected: [RESTRICTED],
    },
    {
      name: "ease-linear (easing token)",
      code: withClasses("ease-linear"),
      expected: [RESTRICTED],
    },
    {
      name: "restricted classes inside cn() arguments, objects, and arrays",
      code: 'import { cn } from "../ui";\n\nexport const classes = (on: boolean) => cn("p-7", { "m-9": on }, ["gap-11"]);\n',
      expected: [RESTRICTED],
      scopes: ["feature"],
    },
    {
      name: "restricted classes inside cva base, variants, and variant arrays",
      code: 'import { cva } from "class-variance-authority";\n\nexport const variants = cva("p-7", {\n  variants: { size: { sm: ["h-7", "flex"], md: "w-9" } },\n});\n',
      expected: [RESTRICTED],
    },
  ]);

  test("restricted classes in cn/cva report every bad class", async () => {
    const result = await lintSample(
      "ui",
      'import { cva } from "class-variance-authority";\n\nexport const variants = cva("p-7", {\n  variants: { size: { sm: ["h-7", "flex"], md: "w-9" } },\n});\n',
    );
    assert.deepEqual(
      result.messages
        .filter((message) => message.ruleId === RESTRICTED)
        .map((message) => /"([^"]+)"/.exec(message.message)?.[1]),
      ["p-7", "h-7", "w-9"],
    );
  });
});

describe("valid feature component", () => {
  runCases([
    {
      name: "a component built from ui parts, icons, and token classes passes",
      code: [
        'import { Plus } from "lucide-react";',
        "",
        'import { Button, Card, cn } from "../ui";',
        "",
        "export function Sample({ busy }: { busy: boolean }) {",
        "  return (",
        '    <Card className="flex flex-col gap-4 p-4">',
        '      <p className={cn("text-sm text-muted-foreground", busy && "opacity-50")}>',
        "        Ready",
        "      </p>",
        '      <Button variant="ghost" size="icon" aria-label="Add">',
        '        <Plus className="size-4" />',
        "      </Button>",
        "    </Card>",
        "  );",
        "}",
        "",
      ].join("\n"),
      expected: [],
      scopes: ["feature"],
    },
  ]);
});

describe("dark mode overrides", () => {
  runCases([
    {
      name: "dark: color override fails in feature code",
      code: withClasses("dark:bg-background"),
      expected: [RESTRICTED],
      scopes: ["feature"],
    },
    {
      name: "dark: is allowed in src/ui",
      code: withClasses("dark:bg-background"),
      expected: [],
      scopes: ["ui"],
    },
  ]);
});

describe("class composition", () => {
  runCases([
    {
      name: "static className and cn() pass",
      code: 'import { cn } from "../ui";\n\nexport function Sample({ on }: { on: boolean }) {\n  return <div className={cn("flex", on && "p-2")} />;\n}\n',
      expected: [],
      scopes: ["feature"],
    },
    {
      name: "conditional className",
      code: 'export function Sample({ on }: { on: boolean }) {\n  return <div className={on ? "flex" : "grid"} />;\n}\n',
      expected: [SYNTAX],
    },
    {
      name: "className from a variable",
      code: 'const classes = "flex";\n\nexport function Sample() {\n  return <div className={classes} />;\n}\n',
      expected: [SYNTAX],
    },
    {
      name: "template className with an expression",
      code: "export function Sample({ extra }: { extra: string }) {\n  return <div className={`flex ${extra}`} />;\n}\n",
      expected: [SYNTAX, "better-tailwindcss/enforce-consistent-line-wrapping"],
    },
    {
      name: "cva variant call without cn()",
      code: 'import { buttonVariants } from "../ui";\n\nexport function Sample() {\n  return <div className={buttonVariants()} />;\n}\n',
      expected: [SYNTAX],
      scopes: ["feature"],
    },
    {
      name: "string concatenation inside cn()",
      code: 'import { cn } from "../ui";\n\nexport const classes = (size: string) => cn("p-" + size);\n',
      expected: [SYNTAX, "better-tailwindcss/no-concatenated-classes"],
      scopes: ["feature"],
    },
  ]);
});

describe("raw elements and primitive imports: feature code versus src/ui", () => {
  for (const element of ["button", "input", "select", "textarea", "dialog"]) {
    const code = `export function Sample() {\n  return <${element} />;\n}\n`;
    test(`feature: raw <${element}> fails`, async () => {
      assert.ok(ruleIds(await lintSample("feature", code)).includes(SYNTAX));
    });
    test(`ui: raw <${element}> is not restricted by no-restricted-syntax`, async () => {
      assert.ok(!ruleIds(await lintSample("ui", code)).includes(SYNTAX));
    });
  }

  runCases([
    {
      name: "raw <button> in feature code",
      code: 'import { cn } from "../ui";\n\nexport function Sample() {\n  return (\n    <button\n      type="button"\n      className={cn("min-h-8", "pointer-coarse:min-h-11")}\n    />\n  );\n}\n',
      expected: [SYNTAX],
      scopes: ["feature"],
    },
    {
      name: "raw <button> with minimum heights in src/ui",
      code: 'import { cn } from "./cn";\n\nexport function Sample() {\n  return (\n    <button\n      type="button"\n      className={cn("min-h-8", "pointer-coarse:min-h-11")}\n    />\n  );\n}\n',
      expected: [],
      scopes: ["ui"],
    },
    {
      name: 'createElement("button") in feature code',
      code: 'import { createElement } from "react";\n\nexport const element = createElement("button");\n',
      expected: [SYNTAX],
      scopes: ["feature"],
    },
    {
      name: "Radix import in feature code",
      code: 'import { Root } from "@radix-ui/react-dialog";\n\nexport const Dialog = Root;\n',
      expected: [IMPORTS],
      scopes: ["feature"],
    },
    {
      name: "Radix import in src/ui",
      code: 'import { Root } from "@radix-ui/react-dialog";\n\nexport const Dialog = Root;\n',
      expected: [],
      scopes: ["ui"],
    },
    {
      name: "Radix re-export in feature code",
      code: 'export { Root } from "@radix-ui/react-dialog";\n',
      expected: [IMPORTS],
      scopes: ["feature"],
    },
    {
      name: "dynamic Radix import in feature code",
      code: 'export const load = () => import("@radix-ui/react-dialog");\n',
      expected: [SYNTAX],
      scopes: ["feature"],
    },
    {
      name: "dynamic Radix import in src/ui",
      code: 'export const load = () => import("@radix-ui/react-dialog");\n',
      expected: [],
      scopes: ["ui"],
    },
    {
      name: "clsx import in feature code",
      code: 'import { clsx } from "clsx";\n\nexport const classes = clsx("flex");\n',
      expected: [IMPORTS],
      scopes: ["feature"],
    },
    {
      name: "clsx import in src/ui",
      code: 'import { clsx } from "clsx";\n\nexport const classes = clsx("flex");\n',
      expected: [],
      scopes: ["ui"],
    },
    {
      name: "deep ui import in feature code",
      code: 'import { Button } from "../ui/button";\n\nexport const Sample = Button;\n',
      expected: [IMPORTS],
      scopes: ["feature"],
    },
    {
      name: "ui index import in feature code",
      code: 'import { Button } from "../ui";\n\nexport const Sample = Button;\n',
      expected: [],
      scopes: ["feature"],
    },
    {
      name: "src/ui importing feature code",
      code: 'export const load = () => import("../features/shell/TopBar");\n',
      expected: [SYNTAX],
      scopes: ["ui"],
    },
  ]);
});

describe("interactive minimum heights", () => {
  runCases([
    {
      name: "Button height override in feature code",
      code: 'import { Button } from "../ui";\n\nexport function Sample() {\n  return <Button className="h-6">Go</Button>;\n}\n',
      expected: [SYNTAX],
      scopes: ["feature"],
    },
    {
      name: "Input min-height override inside cn()",
      code: 'import { cn, Input } from "../ui";\n\nexport function Sample({ on }: { on: boolean }) {\n  return <Input className={cn("w-full", on && "min-h-6")} />;\n}\n',
      expected: [SYNTAX],
      scopes: ["feature"],
    },
    {
      name: "Button without height classes passes",
      code: 'import { Button } from "../ui";\n\nexport function Sample() {\n  return <Button className="w-full">Go</Button>;\n}\n',
      expected: [],
      scopes: ["feature"],
    },
    {
      name: "raw <button> without minimum heights",
      code: 'export function Sample() {\n  return <button type="button" className="flex" />;\n}\n',
      expected: ["croffle/interactive-min-height"],
      scopes: ["ui"],
    },
    {
      name: "raw <input> without touch height",
      code: 'export function Sample() {\n  return <input className="min-h-8" />;\n}\n',
      expected: ["croffle/interactive-min-height"],
      scopes: ["ui"],
    },
    {
      name: "raw <button> with a cva variant below the minimum",
      code: 'import { cva } from "class-variance-authority";\n\nimport { cn } from "./cn";\n\nconst variants = cva(cn("min-h-8", "pointer-coarse:min-h-11"), {\n  variants: { size: { xs: "h-6" } },\n});\n\nexport function Sample() {\n  return <button className={cn(variants({ size: "xs" }))} />;\n}\n',
      expected: ["croffle/interactive-min-height"],
      scopes: ["ui"],
    },
  ]);
});

describe("icons", () => {
  runCases([
    {
      name: "icon with size-4 passes",
      code: 'import { Plus } from "lucide-react";\n\nexport function Sample() {\n  return <Plus className="size-4" />;\n}\n',
      expected: [],
    },
    {
      name: "icon sized with h-8 w-8",
      code: 'import { Plus } from "lucide-react";\n\nexport function Sample() {\n  return <Plus className="h-8 w-8" />;\n}\n',
      expected: ["croffle/icon-size"],
    },
    {
      name: "icon without a size class",
      code: 'import { Plus } from "lucide-react";\n\nexport function Sample() {\n  return <Plus />;\n}\n',
      expected: ["croffle/icon-size"],
    },
    {
      name: "icon with a numeric size prop",
      code: 'import { Plus } from "lucide-react";\n\nexport function Sample() {\n  return <Plus size={18} className="size-4" />;\n}\n',
      expected: ["croffle/icon-size", SYNTAX],
    },
    {
      name: "icon with size-8",
      code: 'import { Plus } from "lucide-react";\n\nexport function Sample() {\n  return <Plus className="size-8" />;\n}\n',
      expected: ["croffle/icon-size", RESTRICTED],
    },
    {
      name: "icon with size-3.5 outside the buttons under a message",
      code: 'import { Plus } from "lucide-react";\n\nexport function Sample() {\n  return <Plus className="size-3.5" />;\n}\n',
      expected: ["croffle/icon-size", RESTRICTED],
    },
    {
      name: "numeric width on <svg>",
      code: 'export function Sample() {\n  return <svg width="24" className="size-6" />;\n}\n',
      expected: [SYNTAX],
    },
    {
      name: "SVG geometry width is allowed",
      code: 'export function Sample() {\n  return (\n    <svg viewBox="0 0 20 20" className="size-5">\n      <rect x="4" y="4" width="5" height="5" />\n    </svg>\n  );\n}\n',
      expected: [],
    },
  ]);
});

describe("inline style, raw colors, and other restricted syntax", () => {
  runCases([
    {
      name: "inline style prop",
      code: "export function Sample() {\n  return <div style={{ padding: 4 }} />;\n}\n",
      expected: ["croffle/no-inline-style"],
    },
    {
      name: "inline style through a spread",
      code: "export function Sample() {\n  return <div {...{ style: { padding: 4 } }} />;\n}\n",
      expected: ["croffle/no-inline-style"],
    },
    {
      name: "inline CSS variable (allowlist is empty for other files)",
      code: 'export function Sample({ width }: { width: number }) {\n  return <div style={{ "--screen-width": width }} />;\n}\n',
      expected: ["croffle/no-inline-style"],
    },
    {
      name: "inline pane width variable outside PaneColumns",
      code: 'export function Sample({ width }: { width: number }) {\n  return <div style={{ "--workspace-roster": width }} />;\n}\n',
      expected: ["croffle/no-inline-style"],
    },
    {
      name: "inline screen preview width variable outside ViewerFrame",
      code: 'export function Sample({ width }: { width: string }) {\n  return <div style={{ "--screen-preview-width": width }} />;\n}\n',
      expected: ["croffle/no-inline-style"],
    },
    {
      name: "inline screen offset variable outside ViewerFrame",
      code: 'export function Sample({ x }: { x: string }) {\n  return <div style={{ "--screen-offset-x": x }} />;\n}\n',
      expected: ["croffle/no-inline-style"],
    },
    {
      name: "raw hex color",
      code: 'export const color = "#ff0000";\n',
      expected: ["croffle/no-raw-color"],
      scopes: ["feature", "ui", "featureTs"],
    },
    {
      name: "rgb() color",
      code: 'export const color = "rgb(255 0 0)";\n',
      expected: ["croffle/no-raw-color"],
      scopes: ["feature", "featureTs"],
    },
    {
      name: "hsl() color in a template",
      code: "export const color = (alpha: number) => `hsl(0 0% 0% / ${String(alpha)})`;\n",
      expected: ["croffle/no-raw-color"],
      scopes: ["feature"],
    },
    {
      name: "oklch() color",
      code: 'export const color = "oklch(0.5 0.1 200)";\n',
      expected: ["croffle/no-raw-color"],
      scopes: ["feature"],
    },
    {
      name: "fragment link is not a color",
      code: 'export function Sample() {\n  return <a href="#add">Add</a>;\n}\n',
      expected: [],
    },
    {
      name: "dangerouslySetInnerHTML",
      code: "export function Sample({ html }: { html: string }) {\n  return <div dangerouslySetInnerHTML={{ __html: html }} />;\n}\n",
      expected: [SYNTAX],
    },
    {
      name: "<style> element",
      code: 'export function Sample() {\n  return <style>{".x{}"}</style>;\n}\n',
      expected: [SYNTAX],
    },
  ]);
});

describe("eslint-disable restrictions", () => {
  const bad = 'export const color = "#ff0000";\n';
  runCases([
    {
      name: "file-level blanket disable",
      code: `/* eslint-disable */\n${bad}`,
      expected: [
        "@eslint-community/eslint-comments/disable-enable-pair",
        "@eslint-community/eslint-comments/no-restricted-disable",
        "@eslint-community/eslint-comments/no-unlimited-disable",
        "@eslint-community/eslint-comments/no-use",
        "@eslint-community/eslint-comments/require-description",
      ],
      scopes: ["feature"],
    },
    {
      name: "file-level disable of one rule with a description",
      code: `/* eslint-disable croffle/no-raw-color -- reason */\n${bad}`,
      expected: [
        "@eslint-community/eslint-comments/disable-enable-pair",
        "@eslint-community/eslint-comments/no-use",
      ],
      scopes: ["feature"],
    },
    {
      name: "line disable without a description",
      code: `// eslint-disable-next-line croffle/no-raw-color\n${bad}`,
      expected: ["@eslint-community/eslint-comments/require-description"],
      scopes: ["feature"],
    },
    {
      name: "line disable without rule names",
      code: `// eslint-disable-next-line -- reason\n${bad}`,
      expected: [
        "@eslint-community/eslint-comments/no-restricted-disable",
        "@eslint-community/eslint-comments/no-unlimited-disable",
      ],
      scopes: ["feature"],
    },
    {
      name: "inline rule configuration",
      code: `/* eslint croffle/no-raw-color: "off" -- reason */\n${bad}`,
      expected: ["@eslint-community/eslint-comments/no-use"],
      scopes: ["feature"],
    },
    {
      name: "disabling the directive rules themselves",
      code: 'export const color = "#ff0000"; // eslint-disable-line croffle/no-raw-color, @eslint-community/eslint-comments/require-description\n',
      expected: [
        "(directive)",
        "@eslint-community/eslint-comments/no-restricted-disable",
        "@eslint-community/eslint-comments/require-description",
      ],
      scopes: ["feature"],
    },
    {
      name: "unused disable",
      code: '// eslint-disable-next-line croffle/no-raw-color -- reason\nexport const color = "red";\n',
      expected: ["(directive)"],
      scopes: ["feature"],
    },
    {
      name: "described line disable of one rule",
      code: `// eslint-disable-next-line croffle/no-raw-color -- reason\n${bad}`,
      expected: [],
      scopes: ["feature"],
    },
  ]);

  test("the design gate counts suppressions against a zero budget", async () => {
    assert.equal(SUPPRESSION_BUDGET, 0);
    const suppressed = await lintSample(
      "feature",
      `// eslint-disable-next-line croffle/no-raw-color -- brand color\n${bad}`,
    );
    const clean = await lintSample("feature", "export const value = 1;\n");

    const failing = evaluateGate([suppressed, clean], { cwd: WEB_DIR });
    assert.equal(failing.problems, 0);
    assert.deepEqual(failing.suppressions, [
      {
        file: path.normalize(SAMPLE_PATHS.feature),
        line: 2,
        ruleId: "croffle/no-raw-color",
        justification: "brand color",
      },
    ]);
    assert.equal(failing.passed, false);

    assert.equal(
      evaluateGate([suppressed], { cwd: WEB_DIR, budget: 1 }).passed,
      true,
    );
    assert.equal(evaluateGate([clean], { cwd: WEB_DIR }).passed, true);

    const broken = await lintSample("feature", bad);
    assert.equal(evaluateGate([broken], { cwd: WEB_DIR }).passed, false);
  });
});

for (const { name, filePath, allowed } of [
  {
    name: "PaneColumns may set only the pane width variables inline",
    filePath: "src/features/shell/PaneColumns.tsx",
    allowed: ["--workspace-roster", "--workspace-screen"],
  },
  {
    name: "ViewerFrame may set only the screen's width and offset variables inline",
    filePath: "src/features/screen/ViewerFrame.tsx",
    allowed: [
      "--screen-preview-width",
      "--screen-offset-x",
      "--screen-offset-y",
      "--screen-dock-width",
    ],
  },
]) {
  describe(name, () => {
    for (const property of [
      "--workspace-roster",
      "--workspace-screen",
      "--screen-preview-width",
      "--screen-offset-x",
      "--screen-offset-y",
      "--screen-dock-width",
      "--screen-width",
      "width",
      "left",
      "transform",
    ]) {
      const expected = allowed.includes(property)
        ? []
        : ["croffle/no-inline-style"];
      test(`${property}: ${expected.length === 0 ? "allowed" : "rejected"}`, async () => {
        const [result] = await eslint.lintText(
          `export function Sample({ width }: { width: number }) {\n  return <div style={{ "${property}": width }} />;\n}\n`,
          { filePath },
        );
        assert.ok(result);
        assert.deepEqual(ruleIds(result), expected);
      });
    }
  });
}

describe("better-tailwindcss recommended-error rules", () => {
  const recommended = Object.keys(
    betterTailwindcss.configs["recommended-error"].rules,
  );

  test("the recommended set is the expected one", () => {
    assert.deepEqual([...recommended].sort(), [
      "better-tailwindcss/enforce-canonical-classes",
      "better-tailwindcss/enforce-consistent-class-order",
      "better-tailwindcss/enforce-consistent-line-wrapping",
      "better-tailwindcss/no-concatenated-classes",
      "better-tailwindcss/no-conflicting-classes",
      "better-tailwindcss/no-deprecated-classes",
      "better-tailwindcss/no-duplicate-classes",
      "better-tailwindcss/no-unknown-classes",
      "better-tailwindcss/no-unnecessary-whitespace",
    ]);
  });

  for (const scope of /** @type {const} */ (["feature", "ui"])) {
    test(`${scope}: every recommended rule and no-restricted-classes is an error, with tokens.css as entry point`, async () => {
      const config = await eslint.calculateConfigForFile(SAMPLE_PATHS[scope]);
      for (const rule of [...recommended, RESTRICTED]) {
        const setting = config.rules[rule];
        assert.equal(
          Array.isArray(setting) ? setting[0] : setting,
          2,
          `${rule} must be an error`,
        );
      }
      const entryPoint = config.settings["better-tailwindcss"].entryPoint;
      assert.equal(entryPoint, path.join(WEB_DIR, "src/tokens.css"));
      assert.ok(existsSync(entryPoint));
      assert.deepEqual(config.rules["croffle/no-inline-style"], [
        2,
        { allow: [] },
      ]);
    });
  }

  runCases([
    {
      name: "enforce-consistent-class-order",
      code: withClasses("p-2 flex"),
      expected: ["better-tailwindcss/enforce-consistent-class-order"],
    },
    {
      name: "enforce-canonical-classes",
      code: withClasses("grow-1"),
      expected: ["better-tailwindcss/enforce-canonical-classes"],
    },
    {
      name: "enforce-consistent-line-wrapping",
      code: withClasses(
        "flex min-h-8 items-center justify-center gap-2 rounded-md border bg-card px-3 text-sm",
      ),
      expected: ["better-tailwindcss/enforce-consistent-line-wrapping"],
    },
    {
      name: "no-duplicate-classes",
      code: withClasses("flex flex"),
      expected: ["better-tailwindcss/no-duplicate-classes"],
    },
    {
      name: "no-deprecated-classes",
      code: withClasses("flex-grow"),
      expected: [
        "better-tailwindcss/no-deprecated-classes",
        "better-tailwindcss/enforce-canonical-classes",
      ],
    },
    {
      name: "no-unnecessary-whitespace",
      code: withClasses("flex  p-2"),
      expected: ["better-tailwindcss/no-unnecessary-whitespace"],
    },
    {
      name: "no-concatenated-classes",
      code: "export const classes = (size: number) => {\n  const className = `p-${String(size)}`;\n  return className;\n};\n",
      expected: [
        "better-tailwindcss/no-concatenated-classes",
        "better-tailwindcss/enforce-consistent-line-wrapping",
      ],
    },
    {
      name: "no-unknown-classes",
      code: withClasses("not-a-tailwind-class"),
      expected: [UNKNOWN],
    },
    {
      name: "no-conflicting-classes",
      code: withClasses("flex grid"),
      expected: ["better-tailwindcss/no-conflicting-classes"],
    },
    {
      name: "h-8 w-8 is not collapsed to size-8",
      code: withClasses("h-8 w-8"),
      expected: [],
    },
  ]);
});

describe("general TypeScript and React rules", () => {
  runCases([
    {
      name: "type-aware rule: floating promise",
      code: "export function run() {\n  Promise.resolve(1);\n}\n",
      expected: ["@typescript-eslint/no-floating-promises"],
      scopes: ["feature", "featureTs"],
    },
    {
      name: "eqeqeq",
      code: "export const same = (a: unknown, b: unknown) => a == b;\n",
      expected: ["eqeqeq"],
      scopes: ["featureTs"],
    },
    {
      name: "no-console",
      code: 'export function log() {\n  console.log("x");\n}\n',
      expected: ["no-console"],
      scopes: ["featureTs"],
    },
    {
      name: "explicit any",
      code: "export const value: any = 1;\n",
      expected: ["@typescript-eslint/no-explicit-any"],
      scopes: ["featureTs"],
    },
    {
      name: "rules of hooks",
      code: 'import { useState } from "react";\n\nexport function Sample({ on }: { on: boolean }) {\n  if (on) {\n    useState(0);\n  }\n  return null;\n}\n',
      expected: ["react-hooks/rules-of-hooks"],
      scopes: ["feature"],
    },
  ]);
});
