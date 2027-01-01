/**
 * croffle/settings-structure: Settings screens use the shared Settings*
 * containers of the ui index in their hierarchy (Shell > Page > Section >
 * Group > rows or bespoke lists), so every page shares one header, spacing,
 * and layout. Applies to files that import a Settings* primitive.
 *
 * - The containers take no className and no spread props. SettingsSelect
 *   and other controls keep their native props.
 * - Shell is a top-level surface, never nested in a dialog or wrapper.
 *   Each other container sits directly in its parent: Page in Shell,
 *   Section in Page or in the DetailPage that opens over one, Group in
 *   Section, Row in Group. "Directly"
 *   looks through fragments, conditionals, and callbacks such as map(), and
 *   rows also through ul/ol/li list markup. A container at the root of a
 *   component's returned tree is composition and passes.
 * - SettingsPage and SettingsSection take no raw DOM elements or text as
 *   direct children, so no hand-made spacing or header wrappers.
 * - No h1-h6 or role="heading": the containers own every Settings heading.
 */

/** @import { Rule } from "eslint" */

/** Specifiers of the ui index from feature code (`../../ui`, `../ui/index`). */
const UI_INDEX = /(?:^|\/)ui(?:\/index(?:\.tsx?)?)?$/;
const SETTINGS_PRIMITIVE = /^Settings[A-Z]\w*$/;
const HEADING = /^h[1-6]$/;

/** The element each container must sit in directly. */
const PARENT = new Map([
  ["SettingsShell", null],
  ["SettingsPage", "SettingsShell"],
  ["SettingsSection", "SettingsPage"],
  ["SettingsGroup", "SettingsSection"],
  ["SettingsRow", "SettingsGroup"],
]);
const NO_DOM_CHILDREN = new Set(["SettingsPage", "SettingsSection"]);
const LIST_MARKUP = new Set(["ul", "ol", "li"]);

/**
 * Nearest enclosing JSX element, looking through expressions and callbacks
 * and through children-path elements named in `skip`. `viaAttribute` tells
 * whether the path passed through a prop instead of the children.
 * @param {any} node
 * @param {ReadonlySet<string>} [skip]
 * @returns {{ element: any, name: string, viaAttribute: boolean } | null}
 */
function nearestElement(node, skip) {
  let viaAttribute = false;
  for (let current = node.parent; current; current = current.parent) {
    if (current.type === "JSXAttribute") {
      viaAttribute = true;
    } else if (current.type === "JSXElement") {
      const name = current.openingElement.name;
      const text = name.type === "JSXIdentifier" ? name.name : "";
      if (viaAttribute || !skip?.has(text)) {
        return { element: current, name: text, viaAttribute };
      }
    }
  }
  return null;
}

/** @type {Rule.RuleModule} */
export const settingsStructure = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Build Settings screens from the shared Settings* containers in their hierarchy, without headings, wrappers, or style overrides.",
    },
    schema: [],
    messages: {
      override:
        "{{ name }} owns its layout and styling; do not pass {{ what }}.",
      parent:
        "{{ name }} must sit directly inside {{ parent }}, not inside <{{ actual }}>.",
      surface:
        "SettingsShell is a top-level surface; do not nest it inside <{{ actual }}>.",
      domChild:
        "<{{ element }}> is not allowed directly inside {{ parent }}; use SettingsSection and SettingsGroup (or a component) instead of hand-made wrappers.",
      textChild:
        "Text is not allowed directly inside {{ parent }}; use the description prop or a SettingsGroup.",
      rawHeading:
        "Settings screens do not render their own headings; SettingsPage and SettingsSection titles are the headings.",
    },
  },
  create(context) {
    /** Local name -> exported name of value imports from the ui index. */
    const ui = new Map();
    let active = false;

    /** @param {any} node JSXText or a string in an expression container */
    function checkText(node) {
      const parent = nearestElement(node);
      const name = parent && ui.get(parent.name);
      if (parent && !parent.viaAttribute && NO_DOM_CHILDREN.has(name)) {
        context.report({
          node,
          messageId: "textChild",
          data: { parent: name },
        });
      }
    }

    return {
      /** @param {any} node */
      ImportDeclaration(node) {
        if (node.importKind === "type" || !UI_INDEX.test(node.source.value)) {
          return;
        }
        for (const specifier of node.specifiers) {
          if (
            specifier.type === "ImportSpecifier" &&
            specifier.importKind !== "type"
          ) {
            const imported =
              specifier.imported.name ?? specifier.imported.value;
            ui.set(specifier.local.name, imported);
            active ||= SETTINGS_PRIMITIVE.test(imported);
          }
        }
      },

      /** @param {any} node */
      JSXElement(node) {
        if (!active || node.openingElement.name.type !== "JSXIdentifier") {
          return;
        }
        const opening = node.openingElement;
        const local = opening.name.name;
        if (/^[a-z]/.test(local)) {
          if (HEADING.test(local)) {
            context.report({ node: opening, messageId: "rawHeading" });
          }
          const parent = nearestElement(node);
          const name = parent && ui.get(parent.name);
          if (parent && !parent.viaAttribute && NO_DOM_CHILDREN.has(name)) {
            context.report({
              node: opening,
              messageId: "domChild",
              data: { element: local, parent: name },
            });
          }
          return;
        }
        const name = ui.get(local);
        if (!PARENT.has(name)) {
          return;
        }
        const required = PARENT.get(name);
        for (const attribute of opening.attributes) {
          const what =
            attribute.type === "JSXSpreadAttribute"
              ? "spread props"
              : ["className", "class"].find((n) => n === attribute.name.name);
          if (what) {
            context.report({
              node: attribute,
              messageId: "override",
              data: { name, what },
            });
          }
        }
        const parent = nearestElement(
          node,
          name === "SettingsRow" ? LIST_MARKUP : undefined,
        );
        if (parent && name === "SettingsShell") {
          context.report({
            node: opening,
            messageId: "surface",
            data: { actual: ui.get(parent.name) ?? (parent.name || "element") },
          });
        } else if (
          parent &&
          (parent.viaAttribute ||
            (ui.get(parent.name) !== required &&
              !(
                name === "SettingsSection" &&
                ui.get(parent.name) === "DetailPage"
              )))
        ) {
          context.report({
            node: opening,
            messageId: "parent",
            data: {
              name,
              parent: required,
              actual: ui.get(parent.name) ?? (parent.name || "element"),
            },
          });
        }
      },

      /** @param {any} node */
      JSXText(node) {
        if (active && node.value.trim() !== "") {
          checkText(node);
        }
      },

      /** @param {any} node */
      "JSXExpressionContainer > Literal"(node) {
        if (
          active &&
          node.parent.parent.type !== "JSXAttribute" &&
          typeof node.value === "string" &&
          node.value.trim() !== ""
        ) {
          checkText(node);
        }
      },

      /** @param {any} node */
      "JSXAttribute[name.name='role']"(node) {
        const value = node.value?.expression ?? node.value;
        if (active && value?.value === "heading") {
          context.report({ node, messageId: "rawHeading" });
        }
      },
    };
  },
};
