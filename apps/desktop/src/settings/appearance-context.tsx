import * as React from "react"
import { ThemeProvider } from "@rawbyte/ui/components/theme-provider"

import {
  type Appearance,
  followAppearance,
  initialAppearance,
  saveAppearance,
} from "@/platform/appearance"

type AppearanceContextValue = {
  appearance: Appearance
  change: (change: Partial<Appearance>) => void
  /** Whether the last change could not be saved and will be lost when the app closes. */
  hasSaveFailed: boolean
}

const AppearanceContext = React.createContext<AppearanceContextValue | null>(
  null
)

/** Applies the theme and density, and keeps them the same in every window. */
export function AppearanceProvider({
  children,
}: {
  children: React.ReactNode
}) {
  const [appearance, setAppearance] = React.useState(initialAppearance)
  const [hasSaveFailed, setHasSaveFailed] = React.useState(false)

  React.useEffect(() => followAppearance(setAppearance), [])

  React.useLayoutEffect(() => {
    document.documentElement.dataset.density = appearance.density
  }, [appearance.density])

  const change = React.useCallback(
    (update: Partial<Appearance>) => {
      const next = { ...appearance, ...update }
      setAppearance(next)
      saveAppearance(next).then(
        () => setHasSaveFailed(false),
        () => setHasSaveFailed(true)
      )
    },
    [appearance]
  )

  const value = React.useMemo(
    () => ({ appearance, change, hasSaveFailed }),
    [appearance, change, hasSaveFailed]
  )

  return (
    <AppearanceContext value={value}>
      <ThemeProvider
        preference={appearance.theme}
        onPreferenceChange={(theme) => change({ theme })}
      >
        {children}
      </ThemeProvider>
    </AppearanceContext>
  )
}

/**
 * Reads and changes how the windows look.
 *
 * @throws {Error} When no {@link AppearanceProvider} is above the component.
 */
export function useAppearance(): AppearanceContextValue {
  const context = React.useContext(AppearanceContext)
  if (!context) {
    throw new Error("useAppearance needs an AppearanceProvider above it")
  }
  return context
}
