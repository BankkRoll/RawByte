/**
 * The head of a documentation page.
 *
 * It is a strict subset of YAML: one `key: value` on each line, where a value may stand in double
 * quotes. Anything else fails the build, so a page cannot carry a setting that does nothing.
 */

/** The groups of the sidebar, in reading order. */
export const SECTIONS = [
  "Start",
  "Guides",
  "Concepts",
  "Workbench",
  "Packs",
  "Reference",
  "Project",
] as const

/** One group of the sidebar. */
export type Section = (typeof SECTIONS)[number]

/** Search engines cut a longer description. */
const MAX_DESCRIPTION = 159

/** The checked head of one page. */
export interface PageHead {
  title: string
  description: string
  section: Section
  /** Position within the section, lowest first. */
  order: number
}

/** The checked head of a legal page. */
export interface LegalHead {
  title: string
  description: string
  /** The day from which the text applies, as `2026-12-25`. */
  effective: string
}

const PAGE_KEYS = ["title", "description", "section", "order"] as const
const LEGAL_KEYS = ["title", "description", "effective"] as const

/**
 * Splits a page into its head and its text.
 *
 * @param source The whole file.
 * @returns The checked head, and the Markdown after it.
 * @throws {Error} When the head is missing, incomplete or has an unknown key or value.
 */
export function readPage(source: string): { head: PageHead; body: string } {
  const { values, body } = split(source, PAGE_KEYS)
  const order = Number(values.order)
  if (!Number.isFinite(order)) throw new Error("`order` must be a number")
  return {
    head: {
      title: values.title,
      description: values.description,
      section: oneOf(SECTIONS, "section", values.section),
      order,
    },
    body,
  }
}

/**
 * Splits a legal page into its head and its text.
 *
 * @param source The whole file.
 * @returns The checked head, and the Markdown after it.
 * @throws {Error} When the head is missing, incomplete or has an unknown key or value.
 */
export function readLegalPage(source: string): {
  head: LegalHead
  body: string
} {
  const { values, body } = split(source, LEGAL_KEYS)
  const date = new Date(`${values.effective}T00:00:00Z`)
  if (
    Number.isNaN(date.getTime()) ||
    date.toISOString().slice(0, 10) !== values.effective
  ) {
    throw new Error("`effective` must be a date such as 2026-12-25")
  }
  return { head: values, body }
}

function split<const K extends string>(
  source: string,
  keys: readonly K[]
): { values: Record<K | "description", string>; body: string } {
  const match = /^---\r?\n(.*?)\r?\n---(?:\r?\n|$)(.*)$/s.exec(source)
  if (match?.[1] === undefined || match[2] === undefined) {
    throw new Error("the page must start with a head between two `---` lines")
  }
  const found = readValues(match[1], keys)
  for (const key of keys) {
    if (!found.get(key)) throw new Error(`add \`${key}\``)
  }
  // The loop above proved that every key has a value.
  const values = Object.fromEntries(found) as Record<K | "description", string>
  const { length } = values.description
  if (length > MAX_DESCRIPTION) {
    throw new Error(
      `\`description\` has ${length} characters, the most is ${MAX_DESCRIPTION}`
    )
  }
  return { values, body: match[2] }
}

function readValues<const K extends string>(
  head: string,
  keys: readonly K[]
): Map<K, string> {
  const values = new Map<K, string>()
  for (const line of head.split(/\r?\n/)) {
    const match = /^([a-z]+): *(.*?) *$/.exec(line)
    if (match?.[1] === undefined || match[2] === undefined) {
      throw new Error(`cannot read this line of the head: ${line}`)
    }
    const key = oneOf(keys, "key", match[1])
    if (values.has(key)) throw new Error(`\`${key}\` is set twice`)
    values.set(key, unquote(match[2]))
  }
  return values
}

function unquote(value: string): string {
  if (!value.startsWith('"')) return value
  const text: unknown = JSON.parse(value)
  if (typeof text !== "string") throw new Error(`not a text: ${value}`)
  return text
}

function oneOf<const T extends string>(
  allowed: readonly T[],
  name: string,
  value: string
): T {
  const found = allowed.find((option) => option === value)
  if (found === undefined) {
    throw new Error(
      `unknown ${name} \`${value}\`, use one of: ${allowed.join(", ")}`
    )
  }
  return found
}
