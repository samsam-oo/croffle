/**
 * Design-system gate (ADR 0013, proposed): lints every file with the full
 * ESLint config (the same as `eslint --max-warnings 0 .`) and counts every
 * problem that an eslint-disable comment suppressed. The gate fails on any
 * error or warning, and when the suppressions exceed SUPPRESSION_BUDGET.
 *
 * Raising the budget is a reviewed change to this file; quality.md requires
 * owner approval for every exception.
 */
import path from "node:path";
import process from "node:process";

import { ESLint } from "eslint";

/** Maximum number of problems that eslint-disable comments may suppress. */
export const SUPPRESSION_BUDGET = 0;

/**
 * @typedef {{ file: string, line: number, ruleId: string | null, justification: string }} Suppression
 * @typedef {{ problems: number, suppressions: Suppression[], budget: number, passed: boolean }} GateOutcome
 */

/**
 * @param {ESLint.LintResult[]} results
 * @param {{ cwd: string, budget?: number }} options
 * @returns {GateOutcome}
 */
export function evaluateGate(results, { cwd, budget = SUPPRESSION_BUDGET }) {
  const problems = results.reduce(
    (sum, result) => sum + result.errorCount + result.warningCount,
    0,
  );
  const suppressions = results.flatMap((result) =>
    result.suppressedMessages.map((message) => ({
      file: path.relative(cwd, result.filePath),
      line: message.line,
      ruleId: message.ruleId,
      justification: message.suppressions
        .map((suppression) => suppression.justification)
        .join("; "),
    })),
  );
  return {
    problems,
    suppressions,
    budget,
    passed: problems === 0 && suppressions.length <= budget,
  };
}

if (import.meta.main) {
  const cwd = path.dirname(import.meta.dirname);
  const eslint = new ESLint({
    cwd,
    errorOnUnmatchedPattern: true,
    // Worker threads, up to half the CPU cores. There is no `cache`: it is
    // keyed on each file alone, and typed rules also depend on other files.
    concurrency: "auto",
  });
  const results = await eslint.lintFiles(["."]);
  const gate = evaluateGate(results, { cwd });
  const output = await (await eslint.loadFormatter("stylish")).format(results);
  if (output) {
    process.stdout.write(output);
  }
  for (const { ruleId, file, line, justification } of gate.suppressions) {
    process.stdout.write(
      `suppressed ${ruleId ?? "(no rule)"} at ${file}:${String(line)} -- ${justification}\n`,
    );
  }
  process.stdout.write(
    `design gate: ${String(gate.problems)} problem(s), ${String(gate.suppressions.length)} eslint-disable suppression(s), budget ${String(gate.budget)}\n`,
  );
  if (!gate.passed) {
    process.exitCode = 1;
  }
}
