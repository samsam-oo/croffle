/**
 * - croffle/i18n: a text of src/i18n must follow a change of the language.
 *   `t` and `tx` are not called while a module loads, nor in `useMemo` or for
 *   the start of a `useState` (`useMemo` takes `t` from `useT` instead), and a
 *   `memo` component, which a render from above skips, calls `useLocale` or
 *   `useT`.
 * - croffle/untranslated: finds English that is still in the code. Off;
 *   `pnpm --dir web run i18n:untranslated` lists it. It guesses, so read what
 *   it reports.
 */

/** @import { Rule } from "eslint" */

const I18N = /(?:^|\/)i18n(?:\/(?:index|text))?$/;
const FROZEN_HOOKS = new Set(["useMemo", "useState"]);

/**
 * The name under which `identifier` was imported from a module that `source`
 * matches, or undefined.
 * @param {any} identifier
 * @param {RegExp} source
 * @param {Rule.RuleContext} context
 * @returns {string | undefined}
 */
function importedName(identifier, source, context) {
  if (identifier.type !== "Identifier") return undefined;
  /** @type {import("eslint").Scope.Scope | null} */
  let scope = context.sourceCode.getScope(identifier);
  while (scope && !scope.set.has(identifier.name)) scope = scope.upper;
  /** @type {any} */
  const definition = scope?.set.get(identifier.name)?.defs[0];
  return definition?.type === "ImportBinding" &&
    definition.node.type === "ImportSpecifier" &&
    source.test(definition.parent.source.value)
    ? definition.node.imported.name
    : undefined;
}

/** @param {any} node */
const isFunction = (node) =>
  node.type === "FunctionDeclaration" ||
  node.type === "FunctionExpression" ||
  node.type === "ArrowFunctionExpression";

/** @type {Rule.RuleModule} */
export const i18n = {
  meta: {
    type: "problem",
    schema: [],
    messages: {
      moduleLevel:
        "A text read while the module loads stays in that language. Keep its key and call t() where it shows.",
      frozen:
        "A text kept by {{hook}} stays in the language of that moment. Take t from useT() and name it in the dependencies of useMemo, or keep the key.",
      memo: "Call useLocale() or useT() in a memo component, or its texts stay in the language of its last render.",
    },
  },
  create(context) {
    /** Memo components around the current node, and whether they follow. */
    /** @type {{ node: any, follows: boolean }[]} */
    const memos = [];
    return {
      CallExpression(node) {
        const callee = importedName(node.callee, I18N, context);
        const memo = memos.at(-1);
        if (memo && (callee === "useLocale" || callee === "useT")) {
          memo.follows = true;
        }
        if (importedName(node.callee, /^react$/, context) === "memo") {
          const [component] = node.arguments;
          if (component && isFunction(component)) {
            memos.push({ node, follows: false });
          }
        }
        if (callee !== "t" && callee !== "tx") return;
        /** @type {any} */
        let child = node;
        let inFunction = false;
        for (
          /** @type {any} */ let parent = node.parent;
          parent;
          child = parent, parent = parent.parent
        ) {
          inFunction ||= isFunction(parent);
          if (
            parent.type === "CallExpression" &&
            parent.arguments[0] === child &&
            FROZEN_HOOKS.has(parent.callee.name)
          ) {
            context.report({
              node,
              messageId: "frozen",
              data: { hook: parent.callee.name },
            });
            return;
          }
        }
        if (!inFunction) context.report({ node, messageId: "moduleLevel" });
      },
      "CallExpression:exit"(node) {
        const memo = memos.at(-1);
        if (memo?.node !== node) return;
        memos.pop();
        if (!memo.follows) {
          context.report({ node: node.callee, messageId: "memo" });
        }
      },
    };
  },
};

const WORDS = /\p{L}{2}/u;
/** Reads like a label or a sentence, not like an identifier. */
const SENTENCE = /^\p{Lu}\p{L}*(?:[ ,’'-].*\p{L}.*|\p{Ll}…?)$/su;
const TEXT_NAME =
  /^(?:aria-(?:label|description|roledescription|valuetext)|alt|description|empty|heading|hint|label|name|placeholder|problem|title|tooltip)$/;

/** @type {Rule.RuleModule} */
export const untranslated = {
  meta: {
    type: "suggestion",
    schema: [],
    messages: { untranslated: "Not translated yet: {{text}}" },
  },
  create(context) {
    /**
     * @param {any} node
     * @param {string} text
     */
    const check = (node, text) => {
      const { parent } = node;
      const name =
        parent.type === "JSXAttribute"
          ? parent.name.name
          : parent.type === "Property" && parent.value === node
            ? (parent.key.name ?? parent.key.value)
            : undefined;
      const shown =
        node.type === "JSXText" || TEXT_NAME.test(String(name))
          ? WORDS.test(text) && !/^[a-z]+(?:[-.][\w-]+)*$/.test(text)
          : SENTENCE.test(text);
      // Errors are for developers, comparisons and imports are not shown.
      if (
        !shown ||
        name === "className" ||
        parent.type === "BinaryExpression" ||
        parent.type === "SwitchCase" ||
        parent.type.startsWith("Import") ||
        parent.type.startsWith("TS") ||
        (parent.type === "NewExpression" && /Error$/.test(parent.callee.name))
      ) {
        return;
      }
      context.report({
        node,
        messageId: "untranslated",
        data: { text: text.replace(/\s+/g, " ").trim() },
      });
    };
    return {
      JSXText(node) {
        check(node, node.value.trim());
      },
      Literal(node) {
        if (typeof node.value === "string") check(node, node.value);
      },
      TemplateLiteral(node) {
        check(
          node,
          node.quasis.map(({ value }) => value.cooked ?? "").join("…"),
        );
      },
    };
  },
};
