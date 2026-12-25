import { execSync } from "node:child_process"

import { findProblems, parseReport } from "./licenses.js"

/** @param {string} command */
const read = (command) =>
  parseReport(
    // COMPAT: Node refuses to start a `.cmd` shim without a shell. The commands are fixed text.
    execSync(command, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 })
  )

const all = read("pnpm licenses list --json")
const shipped = read("pnpm licenses list --prod --json")
const problems = new Set([
  ...findProblems(all, { shipped: false }),
  ...findProblems(shipped, { shipped: true }),
])

if (problems.size > 0) {
  process.stderr.write(
    `error: licenses are not approved:\n  - ${[...problems].join("\n  - ")}\n`
  )
  process.exitCode = 1
} else {
  const count = Object.values(all).flat().length
  process.stdout.write(`ok       licenses of ${count} npm packages\n`)
}
