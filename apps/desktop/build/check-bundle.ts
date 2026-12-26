/**
 * Runs before Tauri makes a package. `tauri build` alone knows nothing of the engine and its helper,
 * and would make an installer for an app that cannot start them.
 */
import { statSync } from "node:fs"
import { resolve } from "node:path"

import { PROGRAMS, STARTED_HERE } from "./programs.ts"

const target = process.env[STARTED_HERE]
if (!target) {
  throw new Error(
    "Packages are built with `pnpm --filter @rawbyte/desktop bundle`."
  )
}
const file = target.includes("windows") ? ".exe" : ""
for (const name of PROGRAMS) {
  const path = resolve(
    import.meta.dirname,
    "../../../target/bundle",
    `${name}-${target}${file}`
  )
  const found = statSync(path, { throwIfNoEntry: false })
  if (!found?.isFile() || found.size === 0) {
    throw new Error(`${path} is missing, and the app does not work without it.`)
  }
}
