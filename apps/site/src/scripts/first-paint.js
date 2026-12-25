// Runs before the first paint, so the page never shows the wrong theme or the wrong system.
;(() => {
  const root = document.documentElement
  let theme = "dark"
  const platform = navigator.platform.toLowerCase()
  let system = platform.startsWith("mac")
    ? "macos"
    : platform.startsWith("linux")
      ? "linux"
      : "windows"
  try {
    theme = localStorage.getItem("theme") ?? theme
    system = localStorage.getItem("system") ?? system
  } catch {
    // Storage can be blocked. The defaults still work.
  }
  const isDark =
    theme === "system"
      ? matchMedia("(prefers-color-scheme: dark)").matches
      : theme !== "light"
  root.classList.add("has-script")
  root.classList.toggle("dark", isDark)
  root.dataset.system = ["macos", "linux"].includes(system) ? system : "windows"
  /** @type {HTMLMetaElement | null} */
  const color = document.querySelector('meta[name="theme-color"]')
  if (color) {
    color.content = (isDark ? color.dataset.dark : color.dataset.light) ?? ""
  }
})()
