/**
 * Builds the installers of this system: `pnpm bundle`, with options for `tauri build` after it.
 *
 * The engine and the helper of its sandbox are programs of their own and have to lie beside the app.
 * Tauri takes such a program only from a file with the name of the target in it, and stops every
 * build of the app while that file is missing. So the files and the setting for them exist only here.
 */
import { spawnSync } from "node:child_process"
import { copyFileSync, mkdirSync, rmSync } from "node:fs"
import { resolve } from "node:path"

import { PROGRAMS, STARTED_HERE } from "./programs.ts"

const APP = resolve(import.meta.dirname, "..")
const ROOT = resolve(APP, "../..")

function run(program: string, args: string[], cwd: string): void {
  const { status, error } = spawnSync(program, args, { cwd, stdio: "inherit" })
  if (error) throw error
  if (status !== 0) process.exit(status ?? 1)
}

/** The target that Rust builds for without being told. */
function ownTarget(): string {
  const { stdout } = spawnSync("rustc", ["-vV"], { encoding: "utf8" })
  const target = /^host: (\S+)$/m.exec(stdout)?.[1]
  if (!target) throw new Error("rustc does not name its target")
  return target
}

const options = process.argv.slice(2)
const asked = options.indexOf("--target")
const chosen = asked === -1 ? undefined : options[asked + 1]
const target = chosen ?? ownTarget()
const file = target.includes("windows") ? ".exe" : ""

const engine = ["build", "--release", "--locked", "--package", "rawbyte-engine"]
run("cargo", chosen ? [...engine, "--target", chosen] : engine, ROOT)

// A program of an earlier build must not stand in for one that is missing now.
const folder = resolve(ROOT, "target/bundle")
rmSync(folder, { recursive: true, force: true })
mkdirSync(folder, { recursive: true })
for (const name of PROGRAMS) {
  copyFileSync(
    resolve(ROOT, "target", chosen ?? "", "release", `${name}${file}`),
    resolve(folder, `${name}-${target}${file}`)
  )
}
process.env[STARTED_HERE] = target

run(
  process.execPath,
  [
    resolve(APP, "node_modules/@tauri-apps/cli/tauri.js"),
    "build",
    "--config",
    "src-tauri/installer/bundle.json",
    ...options,
  ],
  APP
)
