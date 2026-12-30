// RuleTester tests for croffle/i18n and croffle/untranslated.
import { test } from "node:test";

import { RuleTester } from "eslint";

import { i18n, untranslated } from "./i18n.js";

const ruleTester = new RuleTester({
  languageOptions: {
    ecmaVersion: "latest",
    sourceType: "module",
    parserOptions: { ecmaFeatures: { jsx: true } },
  },
});

const IMPORTS = `
  import { memo, useMemo, useState } from "react";
  import { t, useLocale, useT } from "../../i18n";
`;

test("croffle/i18n", () => {
  const code = (/** @type {string} */ source) => IMPORTS + source;
  ruleTester.run("i18n", i18n, {
    valid: [
      code("function Row() { return <p>{t('a.b')}</p>; }"),
      code("const TABLE = { get title() { return t('a.b'); } };"),
      code(
        "function Row() { const t = useT(); return useMemo(() => t('a.b'), [t]); }",
      ),
      code("const Row = memo(function Row() { useLocale(); return <p />; });"),
      "const t = (key) => key; const text = t('a.b');",
    ],
    invalid: [
      {
        code: code("const TITLE = t('a.b');"),
        errors: [{ messageId: "moduleLevel" }],
      },
      {
        code: code("function Row() { return useMemo(() => t('a.b'), []); }"),
        errors: [{ messageId: "frozen" }],
      },
      {
        code: code("function Row() { return useState(t('a.b')); }"),
        errors: [{ messageId: "frozen" }],
      },
      {
        code: code("const Row = memo(function Row() { return t('a.b'); });"),
        errors: [{ messageId: "memo" }],
      },
    ],
  });
});

test("croffle/untranslated", () => {
  const error = { messageId: "untranslated" };
  ruleTester.run("untranslated", untranslated, {
    valid: [
      "<p className='Flex gap'>{t('a.b')} · 3</p>",
      "<Button variant='ghost' aria-label={t('a.b')} />",
      "if (event.key === 'Escape') throw new Error('Not a chat.');",
    ],
    invalid: [
      { code: "<p>no messages</p>", errors: [error] },
      { code: "<Button aria-label='Close' />", errors: [error] },
      { code: "const problem = 'Could not save.';", errors: [error] },
      { code: "const text = `Delete ${name} now`;", errors: [error] },
    ],
  });
});
