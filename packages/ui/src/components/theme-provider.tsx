import * as React from "react"

/** What the person chose. `system` follows the operating system. */
export type ThemePreference = "dark" | "light" | "system"

/** The theme on screen. */
export type Theme = "dark" | "light"

type ThemeContextValue = {
  preference: ThemePreference
  /** The preference after `system` is resolved. */
  theme: Theme
  setPreference: (preference: ThemePreference) => void
}

const ThemeContext = React.createContext<ThemeContextValue | null>(null)

const SYSTEM_QUERY = "(prefers-color-scheme: dark)"

function subscribeToSystem(onChange: () => void) {
  const query = window.matchMedia(SYSTEM_QUERY)
  query.addEventListener("change", onChange)
  return () => query.removeEventListener("change", onChange)
}

function readSystemTheme(): Theme {
  return window.matchMedia(SYSTEM_QUERY).matches ? "dark" : "light"
}

/**
 * Applies the theme to the document and shares it with every component.
 *
 * It does not store the preference. The app owns that, so that all windows change together.
 *
 * @param props.preference The current choice.
 * @param props.onPreferenceChange Called with a new choice, to save it.
 */
export function ThemeProvider({
  preference,
  onPreferenceChange,
  children,
}: {
  preference: ThemePreference
  onPreferenceChange: (preference: ThemePreference) => void
  children: React.ReactNode
}) {
  const system = React.useSyncExternalStore(subscribeToSystem, readSystemTheme)
  const theme = preference === "system" ? system : preference

  React.useLayoutEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark")
  }, [theme])

  const value = React.useMemo(
    () => ({ preference, theme, setPreference: onPreferenceChange }),
    [preference, theme, onPreferenceChange]
  )

  return <ThemeContext value={value}>{children}</ThemeContext>
}

/**
 * Reads the current theme.
 *
 * @throws {Error} When no {@link ThemeProvider} is above the component.
 */
export function useTheme(): ThemeContextValue {
  const context = React.useContext(ThemeContext)
  if (!context) throw new Error("useTheme needs a ThemeProvider above it")
  return context
}
