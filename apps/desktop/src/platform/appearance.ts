/** The one thing the interface asks of the desktop shell: to remember how the windows look. */
import { invoke, isTauri } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import type { ThemePreference } from "@rawbyte/ui/components/theme-provider"

/** The height of rows and controls. */
export type Density = "compact" | "comfortable"

/** How the windows look. */
export type Appearance = { theme: ThemePreference; density: Density }

/** The appearance of a new installation. */
export const DEFAULT_APPEARANCE: Appearance = {
  theme: "dark",
  density: "compact",
}

/**
 * Reads an appearance from outside data. Each unknown value becomes the default.
 *
 * @param value Anything, such as the payload of an event.
 */
export function parseAppearance(value: unknown): Appearance {
  const read = (key: string): unknown =>
    typeof value === "object" && value !== null
      ? Object.getOwnPropertyDescriptor(value, key)?.value
      : undefined
  const theme = read("theme")
  return {
    theme:
      theme === "light" || theme === "system"
        ? theme
        : DEFAULT_APPEARANCE.theme,
    density:
      read("density") === "comfortable"
        ? "comfortable"
        : DEFAULT_APPEARANCE.density,
  }
}

/** Returns the appearance that the shell had saved when the window opened. */
export function initialAppearance(): Appearance {
  return parseAppearance(
    Object.getOwnPropertyDescriptor(globalThis, "__RAWBYTE_APPEARANCE__")?.value
  )
}

/**
 * Saves the appearance for every window. Outside the desktop app there is nowhere to save it, so
 * it lasts until the page closes.
 *
 * @throws When the settings folder cannot be written to.
 */
export async function saveAppearance(appearance: Appearance): Promise<void> {
  if (isTauri()) await invoke("save_appearance", { appearance })
}

/**
 * Follows changes that another window made.
 *
 * @returns A function that stops following.
 */
export function followAppearance(
  onChange: (appearance: Appearance) => void
): () => void {
  if (!isTauri()) return () => undefined
  const subscription = listen("appearance-changed", ({ payload }) =>
    onChange(parseAppearance(payload))
  )
  return () => {
    void subscription.then((stop) => stop())
  }
}
