/**
 * Local ESLint rules for the design system (ADR 0013, proposed).
 *
 * - croffle/no-inline-style: the `style` prop is forbidden, except for CSS
 *   custom properties named in the documented allowlist (option `allow`).
 * - croffle/no-raw-color: no raw hex, rgb(), hsl(), or other CSS color
 *   functions in TypeScript sources; colors come from semantic tokens.
 * - croffle/icon-size: lucide-react icons are sized with size-3.5, size-4,
 *   size-5, or size-6 only: no size/width/height props and no h-* or w-* classes.
 * - croffle/interactive-min-height: raw <button>, <input>, <select>, and
 *   <textarea> elements (only possible in src/ui) carry min-h-8 and
 *   pointer-coarse:min-h-11 and no smaller height.
 * - croffle/settings-structure: Settings screens use the Settings* ui
 *   primitives in their hierarchy (see settings-structure.js).
 * - croffle/i18n and croffle/untranslated: see i18n.js.
 */

import { ICON_SIZES, TOUCH_STEP } from "./design-policy.js";
import { i18n, untranslated } from "./i18n.js";
import { settingsStructure } from "./settings-structure.js";

/** @import { Rule, SourceCode } from "eslint" */

const DESKTOP_MIN_HEIGHT = 8;
const TOUCH_MIN_HEIGHT = Number(TOUCH_STEP);
const TOUCH_VARIANT = "pointer-coarse";

/**
 * Resolves a `const` binding to its initializer.
 * @param {any} identifier
 * @param {SourceCode} sourceCode
 * @returns {any}
 */
function resolveConst(identifier, sourceCode) {
  /** @type {import("eslint").Scope.Scope | null} */
  let scope = sourceCode.getScope(identifier);
  while (scope) {
    const variable = scope.set.get(identifier.name);
    if (variable) {
      const definition = variable.defs[0];
      return definition?.type === "Variable" &&
        definition.parent.kind === "const"
        ? definition.node.init
        : undefined;
    }
    scope = scope.upper;
  }
  return undefined;
}

/**
 * Collects the static class strings of a class expression: string literals,
 * template parts, cn()/cva() arguments, cva definitions called through a
 * `const fooVariants = cva(...)` binding, and other `const` bindings.
 * @param {any} node
 * @param {SourceCode} sourceCode
 * @param {Set<unknown>} [seen]
 * @returns {string[]}
 */
function collectClassStrings(node, sourceCode, seen = new Set()) {
  if (!node || seen.has(node)) {
    return [];
  }
  seen.add(node);
  /** @param {any} child */
  const collect = (child) => collectClassStrings(child, sourceCode, seen);
  switch (node.type) {
    case "Literal":
      return typeof node.value === "string" ? [node.value] : [];
    case "TemplateLiteral":
      return node.quasis.map(
        (/** @type {any} */ quasi) => quasi.value.cooked ?? quasi.value.raw,
      );
    case "JSXExpressionContainer":
      return collect(node.expression);
    case "ArrayExpression":
      return node.elements.flatMap(collect);
    case "ObjectExpression":
      return node.properties.flatMap((/** @type {any} */ property) =>
        property.type === "Property"
          ? [
              ...(property.key.type === "Literal" ? collect(property.key) : []),
              ...collect(property.value),
            ]
          : [],
      );
    case "ConditionalExpression":
      return [...collect(node.consequent), ...collect(node.alternate)];
    case "LogicalExpression":
      return [...collect(node.left), ...collect(node.right)];
    case "CallExpression":
      return [
        ...node.arguments.flatMap(collect),
        ...(node.callee.type === "Identifier" ? collect(node.callee) : []),
      ];
    case "Identifier":
      return collect(resolveConst(node, sourceCode));
    default:
      return [];
  }
}

/**
 * @typedef {{ variants: string[], utility: string }} ParsedClass
 * @param {string[]} strings
 * @returns {ParsedClass[]}
 */
function parseClasses(strings) {
  return strings
    .flatMap((value) => value.split(/\s+/))
    .filter(Boolean)
    .map((token) => {
      const parts = token.split(":");
      const utility = (parts.pop() ?? "").replace(/^!|!$/g, "");
      return { variants: parts, utility };
    });
}

/**
 * @param {any} openingElement
 * @param {string} name
 * @returns {any}
 */
function findAttribute(openingElement, name) {
  return openingElement.attributes.find(
    (/** @type {any} */ attribute) =>
      attribute.type === "JSXAttribute" && attribute.name.name === name,
  );
}

const HEX_COLOR =
  /(?:^|[^\w&#/])#(?:[\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})(?![\w-])/i;
const COLOR_FUNCTION =
  /\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color|color-mix)\(/i;

/** Attributes whose values are URLs or fragment ids, not colors. */
const NON_COLOR_ATTRIBUTES = new Set(["href", "id", "htmlFor", "to"]);

/**
 * @param {string} text
 * @returns {string | undefined}
 */
function findRawColor(text) {
  const hex = HEX_COLOR.exec(text);
  if (hex) {
    return hex[0].replace(/^[^#]/, "");
  }
  const fn = COLOR_FUNCTION.exec(text);
  return fn ? fn[0] : undefined;
}

/**
 * @param {Rule.Node} node
 * @returns {boolean}
 */
function isNonColorAttributeValue(node) {
  const parent = node.parent;
  if (
    parent.type === "JSXAttribute" ||
    parent.type === "JSXExpressionContainer"
  ) {
    /** @type {any} */
    const attribute = parent.type === "JSXAttribute" ? parent : parent.parent;
    return (
      attribute?.type === "JSXAttribute" &&
      NON_COLOR_ATTRIBUTES.has(attribute.name?.name)
    );
  }
  return false;
}

/** @type {Rule.RuleModule} */
const noRawColor = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Disallow raw hex, rgb(), hsl(), and other CSS color values; use semantic color tokens.",
    },
    schema: [],
    messages: {
      rawColor:
        'Raw color "{{ color }}" is not allowed; use a semantic color token from tokens.css.',
    },
  },
  create(context) {
    /**
     * @param {Rule.Node} node
     * @param {string} text
     */
    function check(node, text) {
      const color = findRawColor(text);
      if (color !== undefined && !isNonColorAttributeValue(node)) {
        context.report({ node, messageId: "rawColor", data: { color } });
      }
    }
    return {
      Literal(node) {
        if (typeof node.value === "string") {
          check(node, node.value);
        }
      },
      TemplateElement(node) {
        check(node, node.value.cooked ?? node.value.raw);
      },
    };
  },
};

/**
 * @typedef {{ property: string, reason: string }} StyleAllowance
 */

/** @type {Rule.RuleModule} */
const noInlineStyle = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Disallow the inline style prop, except for allowlisted CSS custom properties carrying dynamic values.",
    },
    schema: [
      {
        type: "object",
        properties: {
          allow: {
            type: "array",
            items: {
              type: "object",
              properties: {
                property: { type: "string", pattern: "^--[a-z][a-z0-9-]*$" },
                reason: { type: "string", minLength: 1 },
              },
              required: ["property", "reason"],
              additionalProperties: false,
            },
          },
        },
        additionalProperties: false,
      },
    ],
    messages: {
      inlineStyle: "The style prop is not allowed; use token classes.",
      notAllowlisted:
        'Style property "{{ property }}" is not in the inline style allowlist; only allowlisted CSS custom properties may be set inline.',
      staticValue:
        'Style property "{{ property }}" must carry a dynamic value, not a literal.',
    },
  },
  create(context) {
    /** @type {{ allow?: StyleAllowance[] }} */
    const options = context.options[0] ?? {};
    const allowed = new Set(
      (options.allow ?? []).map((entry) => entry.property),
    );

    /**
     * @param {any} value the style expression
     * @param {Rule.Node} reportNode
     */
    function checkStyleValue(value, reportNode) {
      if (allowed.size === 0 || value?.type !== "ObjectExpression") {
        context.report({ node: reportNode, messageId: "inlineStyle" });
        return;
      }
      for (const property of value.properties) {
        if (property.type !== "Property" || property.computed) {
          context.report({ node: property, messageId: "inlineStyle" });
          continue;
        }
        const key =
          property.key.type === "Literal"
            ? String(property.key.value)
            : property.key.name;
        if (!allowed.has(key)) {
          context.report({
            node: property,
            messageId: "notAllowlisted",
            data: { property: key },
          });
        } else if (property.value.type === "Literal") {
          context.report({
            node: property,
            messageId: "staticValue",
            data: { property: key },
          });
        }
      }
    }

    return {
      /** @param {any} node */
      JSXAttribute(node) {
        if (node.name.type === "JSXIdentifier" && node.name.name === "style") {
          checkStyleValue(
            node.value?.type === "JSXExpressionContainer"
              ? node.value.expression
              : node.value,
            node,
          );
        }
      },
      /** @param {any} node */
      "JSXSpreadAttribute > ObjectExpression > Property"(node) {
        const key =
          node.key.type === "Literal" ? node.key.value : node.key.name;
        if (!node.computed && key === "style") {
          checkStyleValue(node.value, node);
        }
      },
    };
  },
};

/** @type {Rule.RuleModule} */
const iconSize = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Size lucide-react icons only with size-3.5, size-4, size-5, or size-6.",
    },
    schema: [],
    messages: {
      missingSize: `Icons need a size-${ICON_SIZES.join(", size-")} class.`,
      sizeProp:
        'Do not size icons with the "{{ prop }}" prop; use a size-{{ sizes }} class.',
      widthHeight:
        '"{{ className }}": icons are sized with size-{{ sizes }} only, not h-* or w-*.',
    },
  },
  create(context) {
    const sizes = ICON_SIZES.join(", size-");
    /** @type {Set<string>} */
    const icons = new Set();
    /** @type {Set<string>} */
    const namespaces = new Set();
    return {
      /** @param {any} node */
      ImportDeclaration(node) {
        if (!/^lucide-react(?:\/|$)/.test(String(node.source.value))) {
          return;
        }
        for (const specifier of node.specifiers) {
          (specifier.type === "ImportNamespaceSpecifier"
            ? namespaces
            : icons
          ).add(specifier.local.name);
        }
      },
      /** @param {any} node */
      JSXOpeningElement(node) {
        const isIcon =
          (node.name.type === "JSXIdentifier" && icons.has(node.name.name)) ||
          (node.name.type === "JSXMemberExpression" &&
            node.name.object.type === "JSXIdentifier" &&
            namespaces.has(node.name.object.name));
        if (!isIcon) {
          return;
        }
        for (const prop of ["size", "width", "height"]) {
          const attribute = findAttribute(node, prop);
          if (attribute) {
            context.report({
              node: attribute,
              messageId: "sizeProp",
              data: { prop, sizes },
            });
          }
        }
        const className = findAttribute(node, "className");
        const classes = className
          ? parseClasses(
              collectClassStrings(className.value, context.sourceCode),
            )
          : [];
        for (const { variants, utility } of classes) {
          if (/^(?:min-|max-)?[wh]-/.test(utility)) {
            context.report({
              node: className,
              messageId: "widthHeight",
              data: { className: [...variants, utility].join(":"), sizes },
            });
          }
        }
        if (
          !classes.some(({ utility }) =>
            ICON_SIZES.some((size) => utility === `size-${size}`),
          )
        ) {
          context.report({ node, messageId: "missingSize" });
        }
      },
    };
  },
};

const INTERACTIVE_ELEMENTS = new Set(["button", "input", "select", "textarea"]);

/** @type {Rule.RuleModule} */
const interactiveMinHeight = {
  meta: {
    type: "problem",
    docs: {
      description: `Raw interactive elements need min-h-${String(DESKTOP_MIN_HEIGHT)} and ${TOUCH_VARIANT}:min-h-${String(TOUCH_MIN_HEIGHT)}.`,
    },
    schema: [],
    messages: {
      missing: `<{{ element }}> needs a minimum height of min-h-${String(DESKTOP_MIN_HEIGHT)} and ${TOUCH_VARIANT}:min-h-${String(TOUCH_MIN_HEIGHT)} in its classes.`,
      tooSmall:
        '"{{ className }}" is below the minimum interactive height ({{ minimum }}).',
    },
  },
  create(context) {
    return {
      /** @param {any} node */
      JSXOpeningElement(node) {
        if (
          node.name.type !== "JSXIdentifier" ||
          !INTERACTIVE_ELEMENTS.has(node.name.name)
        ) {
          return;
        }
        const type = findAttribute(node, "type");
        if (
          node.name.name === "input" &&
          type?.value?.type === "Literal" &&
          type.value.value === "hidden"
        ) {
          return;
        }
        const className = findAttribute(node, "className");
        const classes = className
          ? parseClasses(
              collectClassStrings(className.value, context.sourceCode),
            )
          : [];
        let desktop = false;
        let touch = false;
        for (const { variants, utility } of classes) {
          const match = /^(min-h|h|max-h|size)-(\d+(?:\.\d+)?)$/.exec(utility);
          if (!match) {
            continue;
          }
          const [, kind, value] = match;
          const isTouch = variants.includes(TOUCH_VARIANT);
          const minimum = isTouch ? TOUCH_MIN_HEIGHT : DESKTOP_MIN_HEIGHT;
          if (Number(value) < minimum) {
            context.report({
              node: className,
              messageId: "tooSmall",
              data: {
                className: [...variants, utility].join(":"),
                minimum: String(minimum),
              },
            });
          } else if (kind === "min-h" || kind === "h") {
            touch ||= isTouch;
            desktop ||= variants.length === 0;
          }
        }
        if (!desktop || !touch) {
          context.report({
            node,
            messageId: "missing",
            data: { element: node.name.name },
          });
        }
      },
    };
  },
};

/** @type {import("eslint").ESLint.Plugin} */
const plugin = {
  meta: { name: "croffle" },
  rules: {
    i18n,
    untranslated,
    "icon-size": iconSize,
    "interactive-min-height": interactiveMinHeight,
    "no-inline-style": noInlineStyle,
    "no-raw-color": noRawColor,
    "settings-structure": settingsStructure,
  },
};

export default plugin;
