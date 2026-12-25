const DARK = matchMedia("(prefers-color-scheme: dark)")
const KEY = "theme"
const DEFAULT = "dark"

function read(): string {
  try {
    return localStorage.getItem(KEY) ?? DEFAULT
  } catch {
    return DEFAULT
  }
}

function save(choice: string): void {
  try {
    localStorage.setItem(KEY, choice)
  } catch {
    // Storage can be blocked. The choice then lasts until the next page.
  }
}

function apply(choice: string): void {
  const isDark = choice === "system" ? DARK.matches : choice !== "light"
  document.documentElement.classList.toggle("dark", isDark)
  const color = document.querySelector<HTMLMetaElement>(
    'meta[name="theme-color"]'
  )
  if (color) {
    color.content = (isDark ? color.dataset.dark : color.dataset.light) ?? ""
  }
}

/** Connects the theme choice in the footer, and follows the system when that is chosen. */
export function startTheme(): void {
  const inputs = [
    ...document.querySelectorAll<HTMLInputElement>('input[name="theme"]'),
  ]
  let choice = read()
  for (const input of inputs) {
    input.checked = input.value === choice
    input.addEventListener("change", () => {
      choice = input.value
      save(choice)
      apply(choice)
    })
  }
  DARK.addEventListener("change", () => apply(choice))
}
