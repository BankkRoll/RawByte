import {
  createCssVariablesTheme,
  createHighlighter,
  type Highlighter,
} from "shiki"

/** Languages that a code block may name. */
const LANGUAGES = [
  "bash",
  "http",
  "json",
  "powershell",
  "rust",
  "sql",
  "toml",
  "yaml",
] as const

const THEME = "tokens"

/** A run of characters with one color. */
export interface CodePart {
  text: string
  /** Name of the color, such as `keyword`. Empty for plain text. */
  kind: string
}

/** Splits code into colored lines. */
export type Highlight = (code: string, language: string) => CodePart[][]

/**
 * Loads the grammars.
 *
 * The result has color names and no colors, because the content policy forbids inline styles.
 */
export async function createHighlight(): Promise<Highlight> {
  const theme = createCssVariablesTheme({ name: THEME, variablePrefix: "--" })
  const highlighter: Highlighter = await createHighlighter({
    langs: [...LANGUAGES],
    themes: [theme],
  })
  return (code, language) => {
    const plain = language === "text"
    const lang = plain ? "text" : LANGUAGES.find((name) => name === language)
    if (lang === undefined) {
      throw new Error(
        `unknown code language \`${language}\`, use one of: text, ${LANGUAGES.join(", ")}`
      )
    }
    return highlighter.codeToTokensBase(code, { lang, theme }).map((line) =>
      line.map(({ content, color }) => ({
        text: content,
        kind: /^var\(--token-([a-z-]+)\)$/.exec(color ?? "")?.[1] ?? "",
      }))
    )
  }
}
