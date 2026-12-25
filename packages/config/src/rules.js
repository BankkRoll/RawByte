import { findProblems, utilityOf } from "./class-names.js"

const TEXT_ATTRIBUTES = new Set([
  "alt",
  "aria-description",
  "aria-label",
  "aria-placeholder",
  "aria-roledescription",
  "aria-valuetext",
  "label",
  "placeholder",
  "title",
])

/**
 * The parts of a JSX syntax node that these rules read.
 *
 * @typedef {object} JsxNode
 * @property {string} type
 * @property {import("eslint").AST.SourceLocation} loc
 * @property {{ name: string }} [name]
 * @property {unknown} [value]
 * @property {JsxNode} [expression]
 */

/**
 * @param {unknown} value
 * @returns {value is JsxNode}
 */
const isNode = (value) =>
  typeof value === "object" && value !== null && "type" in value

/**
 * Rejects raw colors, palette colors, rounding, shadows and off-scale type.
 *
 * @type {import("eslint").Rule.RuleModule}
 */
const designTokens = {
  meta: {
    type: "problem",
    docs: { description: "Keep every visual value in the token file" },
    messages: { broken: "`{{found}}`: {{reason}}." },
    schema: [],
  },
  create(context) {
    /**
     * @param {import("eslint").Rule.Node} node
     * @param {string} text
     */
    const check = (node, text) => {
      for (const problem of findProblems(text)) {
        context.report({ node, messageId: "broken", data: problem })
      }
    }
    return {
      Literal(node) {
        if (typeof node.value === "string") check(node, node.value)
      },
      TemplateElement(node) {
        check(node, node.value.cooked ?? node.value.raw)
      },
    }
  },
}

/**
 * Rejects `dark:` in screens. A token already differs by theme.
 *
 * @type {import("eslint").Rule.RuleModule}
 */
const noDarkVariant = {
  meta: {
    type: "problem",
    docs: { description: "Let tokens carry the theme difference" },
    messages: {
      broken: "`{{found}}`: use a token that differs by theme instead.",
    },
    schema: [],
  },
  create(context) {
    /**
     * @param {import("eslint").Rule.Node} node
     * @param {string} text
     */
    const check = (node, text) => {
      for (const className of text.split(/\s+/)) {
        const utility = utilityOf(className)
        const variants = className.slice(0, className.lastIndexOf(utility))
        if (/(?:^|:)dark:/.test(variants)) {
          context.report({
            node,
            messageId: "broken",
            data: { found: className },
          })
        }
      }
    }
    return {
      Literal(node) {
        if (typeof node.value === "string") check(node, node.value)
      },
      TemplateElement(node) {
        check(node, node.value.raw)
      },
    }
  },
}

/**
 * Rejects text written directly in a component, so that every sentence can be translated.
 *
 * @type {import("eslint").Rule.RuleModule}
 */
const noHardcodedText = {
  meta: {
    type: "problem",
    docs: { description: "Keep interface text in message files" },
    messages: { broken: "Move this text to the message file: `{{found}}`." },
    schema: [],
  },
  create(context) {
    /**
     * @param {JsxNode} node
     * @param {unknown} value
     */
    const check = (node, value) => {
      if (typeof value === "string" && /\p{L}/u.test(value)) {
        context.report({
          loc: node.loc,
          messageId: "broken",
          data: { found: value.trim() },
        })
      }
    }
    /** @type {Record<string, (node: JsxNode) => void>} */
    const listeners = {
      JSXText(node) {
        check(node, node.value)
      },
      "JSXElement > JSXExpressionContainer > Literal"(node) {
        check(node, node.value)
      },
      JSXAttribute(node) {
        if (!TEXT_ATTRIBUTES.has(node.name?.name ?? "")) return
        const attribute = node.value
        if (!isNode(attribute)) return
        const value =
          attribute.type === "JSXExpressionContainer"
            ? attribute.expression
            : attribute
        if (value?.type === "Literal") check(value, value.value)
      },
    }
    return listeners
  },
}

/**
 * Lint rules that enforce the design and text rules of the interface.
 *
 * @type {import("eslint").ESLint.Plugin}
 */
export const plugin = {
  meta: { name: "rawbyte" },
  rules: {
    "design-tokens": designTokens,
    "no-dark-variant": noDarkVariant,
    "no-hardcoded-text": noHardcodedText,
  },
}
