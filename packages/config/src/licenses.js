/** Licenses that a dependency may use, as SPDX identifiers. */
export const APPROVED = new Set([
  "0BSD",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "CC0-1.0",
  "ISC",
  "MIT",
  "MIT-0",
  "MPL-2.0",
  "Unicode-3.0",
  "Zlib",
])

const TOOL = "a build tool that is not part of the app"

/**
 * Packages allowed under another license, each with its reason. One that is not `shipped` may only
 * be used by development tools.
 *
 * @type {ReadonlyMap<string, { license: string; shipped: boolean; reason: string }>}
 */
export const EXCEPTIONS = new Map([
  [
    "@fontsource-variable/geist-mono",
    {
      license: "OFL-1.1",
      shipped: true,
      reason: "a font, shipped with its license file",
    },
  ],
  [
    "@isaacs/nonrecursive-glob-match",
    { license: "BlueOak-1.0.0", shipped: false, reason: TOOL },
  ],
  ["graceful-fs", { license: "BlueOak-1.0.0", shipped: false, reason: TOOL }],
  ["minimatch", { license: "BlueOak-1.0.0", shipped: false, reason: TOOL }],
  ["caniuse-lite", { license: "CC-BY-4.0", shipped: false, reason: TOOL }],
])

/**
 * Decides whether an SPDX expression can be met with approved licenses only.
 *
 * `AND` binds tighter than `OR`, as in the SPDX specification.
 *
 * @param {string} expression Such as `(MIT OR GPL-3.0-only)`.
 * @returns {boolean} False for anything that cannot be read.
 */
export function isApproved(expression) {
  const tokens = expression.match(/\(|\)|[^\s()]+/g) ?? []
  let position = 0

  /** @returns {boolean} */
  const either = () => {
    let result = both()
    while (tokens[position] === "OR") {
      position += 1
      const right = both()
      result = result || right
    }
    return result
  }
  /** @returns {boolean} */
  const both = () => {
    let result = single()
    while (tokens[position] === "AND") {
      position += 1
      const right = single()
      result = result && right
    }
    return result
  }
  /** @returns {boolean} */
  const single = () => {
    const token = tokens[position]
    position += 1
    if (token !== "(") return token !== undefined && APPROVED.has(token)
    const result = either()
    const isClosed = tokens[position] === ")"
    position += 1
    return result && isClosed
  }

  const result = either()
  return result && position === tokens.length
}

/**
 * Packages grouped by license, as `pnpm licenses list --json` prints them.
 *
 * @typedef {Record<string, { name: string; versions?: string[] }[]>} Report
 */

/**
 * Finds packages that may not be used.
 *
 * @param {Report} report
 * @param {{ shipped: boolean }} options Whether the report covers packages that reach users.
 * @returns {string[]} One line per problem.
 */
export function findProblems(report, { shipped }) {
  return Object.entries(report).flatMap(([license, packages]) =>
    packages
      .filter(({ name }) => {
        if (isApproved(license)) return false
        const exception = EXCEPTIONS.get(name)
        return exception?.license !== license || (shipped && !exception.shipped)
      })
      .map(
        ({ name, versions }) =>
          `${name}@${versions?.join(", ") ?? "unknown"} uses ${license}`
      )
  )
}

/**
 * Reads the output of `pnpm licenses list --json`.
 *
 * @param {string} text
 * @returns {Report}
 * @throws {TypeError} When the output has another shape or lists no packages.
 */
export function parseReport(text) {
  /** @type {unknown} */
  const value = JSON.parse(text)
  if (!isReport(value) || Object.keys(value).length === 0) {
    throw new TypeError("pnpm printed no package list")
  }
  return value
}

/**
 * @param {unknown} value
 * @returns {value is Report}
 */
function isReport(value) {
  return (
    typeof value === "object" &&
    value !== null &&
    Object.values(value).every(
      (packages) =>
        Array.isArray(packages) &&
        packages.every(
          (/** @type {unknown} */ entry) =>
            typeof entry === "object" &&
            entry !== null &&
            "name" in entry &&
            typeof entry.name === "string"
        )
    )
  )
}
