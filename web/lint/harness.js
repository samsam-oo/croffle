/**
 * Test harness: lints code samples with the real web/eslint.config.js.
 *
 * Samples are linted as virtual files at fixed paths inside src/features and
 * src/ui. The only override is parser file discovery: typescript-eslint's
 * project service may type-check these two paths with tsconfig.app.json even
 * though they do not exist on disk. Every rule and setting is the real one.
 */
import path from "node:path";

import { ESLint } from "eslint";

export const WEB_DIR = path.dirname(import.meta.dirname);

export const SAMPLE_PATHS = {
  feature: "src/features/__design_lint_sample__.tsx",
  ui: "src/ui/__design_lint_sample__.tsx",
  featureTs: "src/features/__design_lint_sample_ts__.ts",
};

export const eslint = new ESLint({
  cwd: WEB_DIR,
  overrideConfig: {
    languageOptions: {
      parserOptions: {
        projectService: {
          allowDefaultProject: Object.values(SAMPLE_PATHS),
          defaultProject: "tsconfig.app.json",
        },
      },
    },
  },
});

/**
 * @param {keyof typeof SAMPLE_PATHS} scope
 * @param {string} code
 */
export async function lintSample(scope, code) {
  const [result] = await eslint.lintText(code, {
    filePath: SAMPLE_PATHS[scope],
  });
  if (!result) {
    throw new Error("no lint result");
  }
  return result;
}

/**
 * Sorted, de-duplicated rule ids of a lint result; directive problems
 * without a rule (unused disables) appear as "(directive)".
 * @param {ESLint.LintResult} result
 */
export function ruleIds(result) {
  return [
    ...new Set(
      result.messages.map((message) => message.ruleId ?? "(directive)"),
    ),
  ].sort();
}

/**
 * Wraps a class string in a minimal component.
 * @param {string} classes
 */
export function withClasses(classes) {
  return `export function Sample() {\n  return <div className="${classes}" />;\n}\n`;
}
