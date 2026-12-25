/**
 * Compares the installer with the programs that it installs. Its scripts cannot import their names,
 * and a name that is out of date would leave secrets behind or miss a project.
 */
import { readdirSync, readFileSync } from "node:fs"
import { resolve } from "node:path"
import { expect, it } from "vitest"

const ROOT = resolve(import.meta.dirname, "../../..")
const FOLDER = resolve(ROOT, "apps/desktop/src-tauri/installer")
const read = (path: string) => readFileSync(resolve(ROOT, path), "utf8")
const scripts = readdirSync(FOLDER)
  .filter((name) => /\.ns[ih]$/.test(name))
  .map((name) => readFileSync(resolve(FOLDER, name), "utf8"))
  .join("\n")
const code = scripts.replace(/^\s*;.*$/gm, "")

it("is a copy of the template of the Tauri version in use", () => {
  const { devDependencies } = JSON.parse(read("apps/desktop/package.json")) as {
    devDependencies: Record<string, string>
  }
  expect(scripts).toContain(
    `Last compared with version ${devDependencies["@tauri-apps/cli"]}.`
  )
})

it("never deletes a folder in a way that follows links out of it", () => {
  expect(code).not.toMatch(/RMDir\s+(\/\w+\s+)*\/r/i)
})

it("never ends the engine by force", () => {
  expect(code).toContain(
    `'"\${ENGINE}" --quit "$LOCALAPPDATA\\\${BUNDLEID}\\engine"'`
  )
  expect(code).not.toMatch(/taskkill/i)
  expect(code).not.toMatch(/KillProcess[^\n]*engine/i)
})

it("gives no macro parameter the name of a constant", () => {
  // NSIS ignores case, so inside such a macro the parameter silently replaces the constant.
  const names = (pattern: RegExp) =>
    [...code.matchAll(pattern)].flatMap(([, found = ""]) =>
      found.trim().toLowerCase().split(/\s+/)
    )
  const constants = new Set(names(/^\s*!define (?:\/\w+ )?(\w+)/gm))
  const parameters = names(/^\s*!macro \w+ (.+)$/gm)
  expect(parameters).toContain("folder")
  expect(parameters.filter((name) => constants.has(name))).toEqual([])
})

it("has nothing ticked for removal", () => {
  expect(code).not.toMatch(/BM_SETCHECK|NSD_Check\b|NSD_SetState/)
})

it("uses the names of the engine and its libraries", () => {
  const names: [string, string, string][] = [
    [
      "SECRETS",
      "crates/keychain/src/system/mod.rs",
      'SERVICE: &str = "Rawbyte"',
    ],
    [
      "AUTHORITY_NAME",
      "crates/authority/src/certificate.rs",
      '"Rawbyte Local Authority {id}"',
    ],
    ["PROJECT_FILE", "crates/store/src/place.rs", '"rawbyte.json"'],
    ["DELETED_PROJECTS", "crates/store/src/place.rs", '".rawbyte-deleted"'],
    ["ENGINE", "apps/desktop/src-tauri/src/engine.rs", '"rawbyte-engine.exe"'],
    [
      "ENGINE_DATA",
      "apps/desktop/src-tauri/src/engine.rs",
      'app_local_data_dir()?.join("engine")',
    ],
    [
      "PROJECTS",
      "apps/desktop/src-tauri/src/engine.rs",
      'home_dir()?.join("Rawbyte")',
    ],
  ]
  for (const [define, file, source] of names) {
    expect(read(file)).toContain(source)
    const value = new RegExp(`^!define ${define} "(.*)"`, "m").exec(
      scripts
    )?.[1]
    const name = /"([^"{]+)[^"]*"\)?$/.exec(source)?.[1] ?? ""
    expect(value?.replace("${PRODUCTNAME}", "Rawbyte"), define).toContain(name)
  }
})
