/**
 * Builds the installers of this system: `pnpm bundle`, with options for `tauri build` after it.
 *
 * The engine is a program of its own and has to lie beside the app. Tauri takes such a program only
 * from a file with the name of the target in it, and stops every build of the app while that file is
 * missing. So the file and the setting for it exist only here.
 */
import { spawnSync } from "node:child_process"
import { copyFileSync, mkdirSync } from "node:fs"
import { resolve } from "node:path"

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

const folder = resolve(ROOT, "target/bundle")
mkdirSync(folder, { recursive: true })
copyFileSync(
  resolve(ROOT, "target", chosen ?? "", "release", `rawbyte-engine${file}`),
  resolve(folder, `rawbyte-engine-${target}${file}`)
)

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
