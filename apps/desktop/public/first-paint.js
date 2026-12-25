// Runs before the first paint, so the window never shows the wrong theme. It is a separate file
// because the content policy forbids inline scripts.
;(() => {
  const root = document.documentElement
  const { theme, density } = globalThis.__RAWBYTE_APPEARANCE__ ?? {}
  const isDark =
    theme === "system"
      ? matchMedia("(prefers-color-scheme: dark)").matches
      : theme !== "light"
  root.classList.toggle("dark", isDark)
  root.dataset.density = density === "comfortable" ? "comfortable" : "compact"
})()
