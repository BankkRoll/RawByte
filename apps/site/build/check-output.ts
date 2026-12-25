/** Fails the build when a finished page depends on another host or has a dead link. */

import { readFileSync, readdirSync } from "node:fs"
import { join } from "node:path"

import { SITE_URL } from "../site.config.ts"
import { findProblems, type SiteFiles } from "./output-rules.ts"

const OUTPUT = join(import.meta.dirname, "../dist")
const IS_TEXT = /\.(?:css|html|js|json|svg|txt|xml)$/

const files: SiteFiles = new Map(
  readdirSync(OUTPUT, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => {
      const path = join(entry.parentPath, entry.name)
      const name = path.slice(OUTPUT.length + 1).replaceAll("\\", "/")
      return [name, IS_TEXT.test(name) ? readFileSync(path, "utf8") : ""]
    })
)

const problems = findProblems(files, SITE_URL)
if (problems.length > 0) {
  process.stderr.write(
    `error: the site is not correct:\n  - ${problems.join("\n  - ")}\n`
  )
  process.exitCode = 1
} else {
  process.stdout.write(`ok       links and hosts in ${files.size} files\n`)
}
