// Runs before the first paint, so the page never shows the wrong theme.
;(() => {
  const root = document.documentElement
  let choice = "dark"
  try {
    choice = localStorage.getItem("theme") ?? choice
  } catch {
    // Storage can be blocked. The default theme still works.
  }
  const isDark =
    choice === "system"
      ? matchMedia("(prefers-color-scheme: dark)").matches
      : choice !== "light"
  root.classList.add("has-script")
  root.classList.toggle("dark", isDark)
  /** @type {HTMLMetaElement | null} */
  const color = document.querySelector('meta[name="theme-color"]')
  if (color) {
    color.content = (isDark ? color.dataset.dark : color.dataset.light) ?? ""
  }
})()
