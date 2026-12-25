import type { Token, Tokens } from "marked"

/**
 * The words of some tokens, without formatting.
 *
 * @param tokens Any tokens, with everything inside them.
 */
export function plainText(tokens: readonly Token[]): string {
  return tokens
    .map((token) => {
      switch (token.type) {
        case "space":
        case "hr":
        case "br":
          return " "
        case "code":
        case "codespan":
          return `${(token as Tokens.Code).text} `
        case "keys":
          return keysOf((token as Tokens.Text).text)
        case "list":
          return (token as Tokens.List).items
            .map((item) => `${plainText(item.tokens)} `)
            .join("")
        case "table": {
          const { header, rows } = token as Tokens.Table
          return [header, ...rows]
            .flat()
            .map((cell) => `${plainText(cell.tokens)} `)
            .join("")
        }
        default: {
          const inner = token as Tokens.Generic
          if (inner.tokens !== undefined) {
            const text = plainText(inner.tokens)
            return isBlock(token.type) ? `${text} ` : text
          }
          return (token as Tokens.Text).text
        }
      }
    })
    .join("")
}

/** Keys as they are on Windows and Linux. */
export const keysOf = (text: string): string => text.replace("Mod", "Ctrl")

const isBlock = (type: string) =>
  type === "paragraph" || type === "heading" || type === "blockquote"

/** Removes the line breaks and double spaces that do not show on a page. */
export const collapse = (text: string): string =>
  text.replace(/\s+/g, " ").trim()

/**
 * Makes the anchors of one page the way GitHub does, so links keep working in both places.
 *
 * @returns A function that turns each heading into an anchor that is unique on the page.
 */
export function createSlugger(): (heading: string) => string {
  const used = new Map<string, number>()
  return (heading) => {
    const slug = collapse(heading)
      .toLowerCase()
      .replace(/[^\p{L}\p{N}\p{M}_ -]/gu, "")
      .replaceAll(" ", "-")
    const count = used.get(slug) ?? 0
    used.set(slug, count + 1)
    return count === 0 ? slug : `${slug}-${count}`
  }
}
