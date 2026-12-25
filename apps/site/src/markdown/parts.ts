/**
 * The parts that a page may use besides plain Markdown.
 *
 * A part starts with `:::name label` and ends with `:::`. A part around another one uses more
 * colons. Keys are written as `[[Mod+R]]`, where `Mod` is Ctrl, or Cmd on macOS.
 */

import { Marked, type Token, type Tokens } from "marked"

/** Every part, and whether the text after its name is needed. */
const PARTS = {
  /** Headings with their text, numbered and joined by a line. */
  steps: false,
  /** One `tab` for each operating system. */
  tabs: false,
  tab: true,
  /** What a person should see after a step. */
  result: false,
  /** A list whose entries start with a bold name. */
  facts: false,
  /** Two code blocks side by side. The label names both: `Request | Response`. */
  pair: true,
  /** Folded text. The label is its title. */
  details: true,
  /** A picture of the app, by its name in `src/data/pictures.ts`, and its caption. */
  figure: true,
  /** A drawing, by its name in `src/diagrams`, and its caption. */
  diagram: true,
  /** Headings and tables that share one filter. The label says what is filtered. */
  filter: true,
} as const

/** Name of a part. */
export type PartName = keyof typeof PARTS

/** One part with everything inside it. */
export interface PartToken extends Tokens.Generic {
  type: "part"
  name: PartName
  label: string
  tokens: Token[]
}

/** The operating systems of a `tabs` part, in this order. */
export const SYSTEMS = ["Windows", "macOS", "Linux"] as const

const PART = /^(:{3,})([a-z]+)(?: +([^\n]*))?\n([\s\S]*?)\n?^\1 *(?:\n|$)/m

const isPartName = (name: string): name is PartName =>
  Object.hasOwn(PARTS, name)

/** Whether a token is a part. */
export const isPart = (token: Token): token is PartToken =>
  token.type === "part"

const marked = new Marked({
  gfm: true,
  extensions: [
    {
      name: "part",
      level: "block",
      start: (source) => /^:::/m.exec(source)?.index,
      tokenizer(source) {
        if (!source.startsWith(":::")) return
        const match = PART.exec(source)
        if (match?.index !== 0) {
          throw new Error(`this part has no end: ${source.split("\n", 1)[0]}`)
        }
        const [raw, , name = "", label = "", body = ""] = match
        if (!isPartName(name)) {
          throw new Error(
            `unknown part ${name}, use one of: ${Object.keys(PARTS).join(", ")}`
          )
        }
        if (PARTS[name] !== (label !== "")) {
          throw new Error(
            `${name} ${PARTS[name] ? "needs" : "takes no"} text after its name`
          )
        }
        return {
          type: "part",
          raw,
          name,
          label: label.trim(),
          tokens: this.lexer.blockTokens(body, []),
        } satisfies PartToken
      },
    },
    {
      name: "keys",
      level: "inline",
      start: (source) => source.indexOf("[["),
      tokenizer(source) {
        const match = /^\[\[([^\]]+)\]\]/.exec(source)
        if (match?.[1] === undefined) return
        return { type: "keys", raw: match[0], text: match[1] }
      },
    },
  ],
})

/** Reads the Markdown of a page, with its parts. */
export const readMarkdown = (text: string): Token[] => marked.lexer(text)

/** The blocks of a page without the parts around them, in reading order. */
export function flatten(tokens: readonly Token[]): Token[] {
  return tokens.flatMap((token) =>
    isPart(token) ? flatten(token.tokens) : [token]
  )
}
