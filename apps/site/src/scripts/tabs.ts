import { remember } from "./storage.ts"

const ROOT = document.documentElement

/** Connects the system tabs. A choice holds for every page, and nothing moves on the screen. */
export function startTabs(): void {
  const groups = [...document.querySelectorAll<HTMLElement>("[data-tabs]")]
  const tabsOf = (group: HTMLElement) => [
    ...group.querySelectorAll<HTMLButtonElement>(".tab-list button"),
  ]

  const show = () => {
    for (const group of groups) {
      for (const tab of tabsOf(group)) {
        const isSelected = tab.dataset.system === ROOT.dataset.system
        tab.setAttribute("aria-selected", String(isSelected))
        tab.tabIndex = isSelected ? 0 : -1
      }
    }
  }

  const choose = (tab: HTMLButtonElement) => {
    const before = tab.getBoundingClientRect().top
    ROOT.dataset.system = tab.dataset.system
    remember("system", tab.dataset.system ?? "")
    show()
    // Another group above can change its height. The pressed tab must stay where it is.
    scrollBy(0, tab.getBoundingClientRect().top - before)
  }

  for (const group of groups) {
    const list = group.querySelector(".tab-list")
    list?.setAttribute("role", "tablist")
    list?.setAttribute("aria-label", group.getAttribute("aria-label") ?? "")
    group.removeAttribute("aria-label")
    const tabs = tabsOf(group)
    tabs.forEach((tab, position) => {
      tab.setAttribute("role", "tab")
      const panel = document.getElementById(
        tab.getAttribute("aria-controls") ?? ""
      )
      panel?.setAttribute("role", "tabpanel")
      panel?.setAttribute("aria-labelledby", tab.id)
      tab.addEventListener("click", () => choose(tab))
      tab.addEventListener("keydown", (event) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key]
        if (step === undefined) return
        event.preventDefault()
        const next = tabs[(position + step + tabs.length) % tabs.length]
        if (!next) return
        choose(next)
        next.focus()
      })
    })
  }
  show()
}
