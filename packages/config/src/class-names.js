/**
 * Decides which Tailwind classes and color strings are allowed.
 *
 * Responsibilities: split a class into variants and utility, and name the design rule a utility
 * breaks. The lint rule reports what this module finds.
 */

const PALETTE =
  "(?:slate|gray|zinc|neutral|stone|mauve|olive|mist|taupe|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\\d{2,3}"
const COLOR_UTILITY =
  "(?:bg|text|border(?:-[xytrblse])?|ring(?:-offset)?|outline|fill|stroke|from|via|to|accent|caret|decoration|divide|placeholder|inset-ring)"
const COLOR_FUNCTION = "(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\\("

/** @type {readonly { pattern: RegExp; reason: string }[]} */
const UTILITY_RULES = [
  {
    pattern: /^rounded(?!-none$)(?:$|-)/,
    reason: "corners are square everywhere",
  },
  {
    pattern: /^(?:drop-|text-|inset-)?shadow(?!-none$)(?:$|-)/,
    reason: "depth comes from a border or surface step, not a shadow",
  },
  {
    pattern: new RegExp(`^${COLOR_UTILITY}-(?:${PALETTE}|black|white)(?:$|/)`),
    reason: "use a theme token instead of a palette color",
  },
  {
    pattern: new RegExp(
      `^${COLOR_UTILITY}-\\[(?:color:)?(?:#|${COLOR_FUNCTION})`
    ),
    reason: "color values live only in globals.css",
  },
  {
    pattern: /^(?:bg-(?:gradient|linear|radial|conic)(?:$|-)|(?:from|via|to)-)/,
    reason: "gradients are not part of the design",
  },
  {
    pattern: /^text-(?:lg|xl|\dxl|\[(?:length:)?[\d.]+(?:px|r?em)\])(?:$|\/)/,
    reason:
      "use one of the four type sizes: text-2xs, text-xs, text-sm, text-base",
  },
]

const RAW_COLOR = new RegExp(
  `(?:^|[\\s,(:])(?:#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})(?=$|[\\s,);])|${COLOR_FUNCTION}\\s*[\\d.])`,
  "i"
)

/**
 * Removes variants such as `hover:` or `data-[state=open]:` from a class.
 *
 * @param {string} className One class, without spaces.
 * @returns {string} The utility alone, without a leading or trailing `!`.
 */
export function utilityOf(className) {
  let depth = 0
  let start = 0
  for (let index = 0; index < className.length; index += 1) {
    const character = className.charAt(index)
    if (character === "[" || character === "(") depth += 1
    else if (character === "]" || character === ")") depth -= 1
    else if (character === ":" && depth === 0) start = index + 1
  }
  return className.slice(start).replace(/^!|!$/g, "").replace(/^-/, "")
}

/**
 * Finds every design rule that a string breaks.
 *
 * @param {string} text Any string from source code, such as a class list or a style value.
 * @returns {{ found: string; reason: string }[]} One entry per broken rule.
 */
export function findProblems(text) {
  const problems = []
  for (const className of text.split(/\s+/)) {
    const utility = utilityOf(className)
    const rule = UTILITY_RULES.find(({ pattern }) => pattern.test(utility))
    if (rule) problems.push({ found: className, reason: rule.reason })
  }
  if (problems.length === 0 && RAW_COLOR.test(text)) {
    problems.push({
      found: text.trim(),
      reason: "color values live only in globals.css",
    })
  }
  return problems
}
