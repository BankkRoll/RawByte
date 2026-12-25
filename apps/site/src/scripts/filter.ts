import { wordsOf } from "./search.ts"

/** Connects each filter with the rows of the tables below it. */
export function startFilters(): void {
  for (const box of document.querySelectorAll("[data-filter]")) {
    const input = box.querySelector("input")
    const state = box.querySelector("[role=status]")
    if (!input || !state) continue
    const rows = [...box.querySelectorAll<HTMLElement>("tbody tr")]
    const texts = rows.map((row) => row.textContent.toLowerCase())
    const parts = [...box.querySelectorAll<HTMLElement>("section")]
    state.textContent = String(rows.length)

    const update = () => {
      const words = wordsOf(input.value)
      let shown = 0
      rows.forEach((row, index) => {
        row.hidden = !words.every((word) => texts[index]?.includes(word))
        if (!row.hidden) shown += 1
      })
      for (const part of parts) {
        part.hidden = !part.querySelector("tbody tr:not([hidden])")
      }
      state.textContent =
        words.length === 0 ? String(rows.length) : `${shown} of ${rows.length}`
    }
    input.addEventListener("input", update)
    input.addEventListener("keydown", (event) => {
      if (event.key !== "Escape" || input.value === "") return
      event.preventDefault()
      input.value = ""
      update()
    })
    // A link to a hidden row would lead nowhere.
    addEventListener("hashchange", () => {
      input.value = ""
      update()
    })
  }
}
