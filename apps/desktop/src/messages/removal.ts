import type { Platform } from "@/actions/chords"
import type { RemovalKind } from "@/removal/source"

import { fill } from "./fill.ts"

/** English text about removing the data of Rawbyte. Keys name where the text appears. */
const removalText = {
  title: "Remove my data",
  text: "Do this before you remove Rawbyte from this computer. Tick only what should be deleted. This cannot be undone.",
  windows:
    "The uninstaller of Rawbyte asks what should be deleted. Open Installed apps in the Windows settings, and choose Uninstall for Rawbyte.",
  unavailable:
    "Rawbyte cannot look for your data now, because the engine does not offer it.",
  looking: "Looking for your data",
  findFailed: "Rawbyte could not look for your data. Nothing was deleted.",
  tryAgain: "Try again",
  empty:
    "There are no projects, settings, passwords or certificate of Rawbyte in this account.",

  settings: "Settings",
  settingsText:
    "Appearance, AI setup and the scopes you confirmed. A project that stays asks for its scope again. They are deleted when Rawbyte closes.",
  "secrets.macos": "Passwords and keys in the macOS keychain ({count})",
  "secrets.linux": "Passwords and keys in the system keyring ({count})",
  secretsText:
    "Logins, API keys and saved project keys. Encrypted projects then open only with their passphrase or recovery key, and without either never.",
  authority: "Certificate for HTTPS capture",
  authorityText:
    "The system can ask you to confirm. Its key is deleted too. In Firefox, Java and on other devices, remove the certificate yourself.",
  projects: "Projects ({count}) in {folder}",
  projectsText:
    "All traffic, findings and evidence in them, for good and not into the trash. Projects in other folders stay.",

  remove: "Remove what is ticked",
  nothingTicked: "Tick what should be deleted.",
  denied: "You did not allow it. Nothing was deleted.",
  removing: "Deleting",
  failed:
    "Rawbyte could not finish. Something can be deleted already. This is what is left:",

  "done.all": "Deleted.",
  "done.partly": "These could not be deleted completely:",
  "done.settings":
    "The settings are deleted when Rawbyte closes. Until then, do not change them.",
  "done.macos": "Now quit Rawbyte and move it to the Trash.",
  "done.linux":
    "Now quit Rawbyte and remove its package, or delete the AppImage file.",
} as const

/** Names one text about removing data. */
export type RemovalTextKey = keyof typeof removalText

/**
 * Returns text about removing data.
 *
 * @example r("projects", { count: 2, folder: "/home/ana/Rawbyte" })
 */
export function r(
  key: RemovalTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  return fill(removalText[key], values)
}

/** Names one kind of data as the system calls its place. */
export function removalName(
  kind: RemovalKind,
  platform: Exclude<Platform, "windows">,
  values: Readonly<Record<string, string | number>>
): string {
  return r(kind === "secrets" ? `secrets.${platform}` : kind, values)
}
