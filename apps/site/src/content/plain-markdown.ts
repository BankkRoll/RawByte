import { SITE_URL } from "../../site.config.ts"
import { pictureOf } from "../data/pictures.ts"
import { diagramOf } from "../diagrams/index.tsx"
import { keysOf } from "../markdown/plain-text.ts"
import type { Article } from "./pages.ts"

/**
 * Writes a page as Markdown that any other program can read: without the parts of this site, and
 * with full addresses.
 */
export function plainMarkdown(page: Article): string {
  let isCode = false
  const lines = page.source.split(/\r?\n/).flatMap((line) => {
    if (line.startsWith("```")) isCode = !isCode
    if (isCode || line.startsWith("```")) return [line]
    const part = /^:{3,}(?:([a-z]+)(?: +(.*))?)?$/.exec(line)
    if (part) return describe(part[1], part[2] ?? "")
    return [
      line
        .replace(
          /\[\[([^\]]+)\]\]/g,
          (_, keys: string) => `\`${keysOf(keys)}\``
        )
        .replaceAll("](/", `](${SITE_URL}`),
    ]
  })
  const text = lines.join("\n").replace(/\n{3,}/g, "\n\n")
  const address = new URL(page.path.slice(1), SITE_URL).href
  return `# ${page.title}\n\n${page.description}\n\nSource: ${address}\n\n${text.trim()}\n`
}

function describe(name: string | undefined, label: string): string[] {
  switch (name) {
    case "tab":
    case "details":
      return [`**${label}**`, ""]
    case "result":
      return ["**You should see:**", ""]
    case "pair":
      return [`**${label.replace(" | ", "**, then **")}**`, ""]
    case "figure": {
      const { text, large } = pictureOf(label)
      return [`![${text}](${new URL(large("light"), SITE_URL).href})`, ""]
    }
    case "diagram":
      return [diagramOf(label).text, ""]
    default:
      return []
  }
}
