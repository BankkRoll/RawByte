import type { SearchEntry } from "../content/pages.ts"
import { isSingleKey, onKey } from "./keys.ts"
import { markWords, search, wordsOf } from "./search.ts"

/**
 * Opens the search with its button, `/` or Ctrl+K. The index is a file of this site that loads when
 * the search opens for the first time. What is typed never leaves the page.
 */
export function startSearch(): void {
  const dialog = document.querySelector<HTMLDialogElement>("#site-search")
  const input = dialog?.querySelector("input")
  const list = dialog?.querySelector<HTMLElement>("#site-search-results")
  const state = dialog?.querySelector(".search-state")
  if (!dialog || !input || !list || !state) return

  const hint = state.textContent
  const firstResults = [...list.children]
  let index: Promise<SearchEntry[]> | undefined
  let selected = 0

  const load = async (): Promise<SearchEntry[]> => {
    const response = await fetch(dialog.dataset.index ?? "")
    if (!response.ok) throw new Error(`status ${response.status}`)
    return (await response.json()) as SearchEntry[]
  }

  const select = (next: number) => {
    const options = [...list.children]
    selected = Math.max(0, Math.min(next, options.length - 1))
    options.forEach((option, position) =>
      option.setAttribute("aria-selected", String(position === selected))
    )
    const current = options[selected]
    current?.scrollIntoView({ block: "nearest" })
    if (current) input.setAttribute("aria-activedescendant", current.id)
    else input.removeAttribute("aria-activedescendant")
  }

  const showFirstResults = () => {
    list.replaceChildren(...firstResults)
    input.setAttribute("aria-expanded", "true")
    state.textContent = hint
    select(0)
  }

  const update = async () => {
    const query = input.value
    if (query.trim() === "") {
      showFirstResults()
      // Fetches it now, so that the first letter finds something at once.
      index ??= load()
      index.catch(() => (index = undefined))
      return
    }
    try {
      index ??= load()
      const entries = await index
      // A newer update is on its way.
      if (query !== input.value) return
      const words = wordsOf(query)
      const results = search(entries, query)
      list.replaceChildren(
        ...results.map(({ entry, excerpt }, position) =>
          renderResult(entry, excerpt, words, position, dialog.dataset.base)
        )
      )
      input.setAttribute("aria-expanded", String(results.length > 0))
      state.textContent =
        results.length === 0
          ? `Nothing matches ${query.trim()}.`
          : results.length === 1
            ? "1 result"
            : `${results.length} results`
      select(0)
    } catch {
      index = undefined
      state.textContent =
        "The search index did not load. Check the connection and type again."
    }
  }

  const open = () => {
    if (dialog.open) return
    dialog.showModal()
    input.select()
    void update()
  }

  for (const button of document.querySelectorAll("[data-open-search]")) {
    button.addEventListener("click", open)
  }
  dialog
    .querySelector("[data-close-search]")
    ?.addEventListener("click", () => dialog.close())
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close()
  })
  // A link to a heading of the same page does not load a page, so the dialog must close itself.
  list.addEventListener("click", () => dialog.close())

  input.addEventListener("input", () => void update())
  input.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") select(selected + 1)
    else if (event.key === "ArrowUp") select(selected - 1)
    else if (event.key === "Enter") {
      const current = list.children[selected]
      if (current instanceof HTMLElement) current.click()
    } else return
    event.preventDefault()
  })
  onKey((event) => {
    const isShortcut =
      event.key.toLowerCase() === "k" && (event.ctrlKey || event.metaKey)
    if (!isShortcut && !isSingleKey(event, "/")) return
    event.preventDefault()
    open()
  })
}

function renderResult(
  entry: SearchEntry,
  excerpt: string,
  words: readonly string[],
  position: number,
  base = "/"
): HTMLElement {
  const link = document.createElement("a")
  link.id = `site-search-result-${position}`
  link.role = "option"
  link.tabIndex = -1
  link.href = base + entry.path.slice(1)
  link.append(
    line("result-place", `${entry.section} / ${entry.page}`, []),
    line("result-title", entry.heading || entry.page, words),
    line("result-text", excerpt, words)
  )
  return link
}

function line(
  className: string,
  text: string,
  words: readonly string[]
): HTMLElement {
  const element = document.createElement("div")
  element.className = className
  element.append(
    ...markWords(text, words).map((part) => {
      if (!part.isMatch) return part.text
      const mark = document.createElement("mark")
      mark.textContent = part.text
      return mark
    })
  )
  return element
}
