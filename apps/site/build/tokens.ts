import type { Plugin } from "vite"

const MARKER = "@tokens;"

/**
 * Takes the light and dark color blocks out of the app's token file.
 *
 * @param css The app's `globals.css`.
 * @returns Both blocks, exactly as they are written there.
 * @throws {Error} When one is missing.
 */
export function extractTokens(css: string): { light: string; dark: string } {
  const block = (selector: string) => {
    const start = css.indexOf(`\n${selector} {`)
    const end = css.indexOf("\n}", start)
    if (start === -1 || end === -1) {
      throw new Error(`the app's token file has no ${selector} block`)
    }
    return css.slice(start + 1, end + 2)
  }
  return { light: block(":root"), dark: block(".dark") }
}

/**
 * Reads one value from a block of {@link extractTokens}.
 *
 * @param block The block.
 * @param name Name without the two dashes.
 * @returns The value as written.
 */
export function tokenValue(block: string, name: string): string {
  const value = new RegExp(`^\\s*--${name}:\\s*([^;]+);`, "m").exec(block)?.[1]
  if (value === undefined) throw new Error(`the app has no token --${name}`)
  return value
}

/**
 * Replaces `@tokens;` in a stylesheet with the app's own values, so the two cannot differ.
 *
 * @param read Reads the app's token file.
 */
export function tokens(read: () => string): Plugin {
  return {
    name: "rawbyte:tokens",
    enforce: "pre",
    transform(code, id) {
      if (!id.split("?")[0]?.endsWith(".css") || !code.includes(MARKER)) return
      const { light, dark } = extractTokens(read())
      return { code: code.replace(MARKER, `${light}\n${dark}`), map: null }
    },
  }
}
