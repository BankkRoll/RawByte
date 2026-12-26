/** Keys, memory and the panel of the list of pages. It opens and closes without this script too. */

const WIDE = matchMedia("(width >= 60rem)")
/** Everything around the panel, which cannot be reached while it is open. */
const AROUND =
  ".skip, .notice, .header, .docs-bar, .docs > main, .contents, .footer"

/** Connects the sidebar of a documentation page. */
export function startSidebar(): void {
  const sidebar = document.querySelector<HTMLElement>(".sidebar")
  if (!sidebar) return
  const folds = [...sidebar.querySelectorAll("details")]
  const current = sidebar.querySelector<HTMLElement>("[aria-current]")

  const markEdges = () => {
    const { scrollTop, scrollHeight, clientHeight } = sidebar
    sidebar.toggleAttribute("data-more-above", scrollTop > 1)
    sidebar.toggleAttribute(
      "data-more-below",
      scrollTop + clientHeight < scrollHeight - 1
    )
  }
  sidebar.addEventListener("scroll", markEdges, { passive: true })
  new ResizeObserver(markEdges).observe(sidebar)
  for (const fold of folds) fold.addEventListener("toggle", markEdges)

  // The page itself opens the section it is in. Only what the reader opened is kept, or every
  // section that was ever visited would stay open.
  const kept = new Set(recallOpen())
  addEventListener("pagehide", () => {
    const open = folds
      .filter(
        (fold) =>
          fold.open &&
          (!fold.contains(current) || kept.has(fold.dataset.fold ?? ""))
      )
      .map((fold) => fold.dataset.fold)
    try {
      sessionStorage.setItem(
        "sidebar",
        [Math.round(sidebar.scrollTop), ...open].join("|")
      )
    } catch {
      // The next page then opens only its own section.
    }
  })

  sidebar.addEventListener("keydown", (event) => moveFocus(sidebar, event))
  startPanel(sidebar, current)
}

/** Names of the sections that the reader opened on the page before. */
function recallOpen(): string[] {
  try {
    return (sessionStorage.getItem("sidebar") ?? "").split("|").slice(1)
  } catch {
    return []
  }
}

function moveFocus(sidebar: HTMLElement, event: KeyboardEvent): void {
  const { activeElement } = document
  if (!(activeElement instanceof HTMLElement)) return
  const items = [...sidebar.querySelectorAll<HTMLElement>("a, summary")].filter(
    (item) => item.checkVisibility()
  )
  const position = items.indexOf(activeElement)
  if (position === -1) return
  const fold = activeElement.closest("details")

  const next = (() => {
    switch (event.key) {
      case "ArrowDown":
        return items[position + 1]
      case "ArrowUp":
        return items[position - 1]
      case "Home":
        return items[0]
      case "End":
        return items.at(-1)
      case "ArrowRight":
        if (fold && activeElement.matches("summary")) fold.open = true
        return activeElement
      case "ArrowLeft": {
        const isOpenSummary = activeElement.matches("summary") && fold?.open
        if (isOpenSummary) {
          fold.open = false
          return activeElement
        }
        const outer = activeElement.matches("summary")
          ? fold?.parentElement?.closest("details")
          : fold
        return outer?.querySelector("summary") ?? activeElement
      }
      default:
        return null
    }
  })()
  if (next === null) return
  event.preventDefault()
  next?.focus()
}

/** While the panel covers a small screen, the page behind it cannot be reached. */
function startPanel(sidebar: HTMLElement, current: HTMLElement | null): void {
  // The focus goes back to the button right after this event, so the page must be free again.
  sidebar.addEventListener("beforetoggle", (event) => {
    if (event.newState === "closed") setInert(false)
  })
  sidebar.addEventListener("toggle", (event) => {
    // A section that folds sends the same event.
    if (event.target !== sidebar || event.newState !== "open") return
    setInert(true)
    current?.scrollIntoView({ block: "center" })
    current?.focus({ preventScroll: true })
  })
  WIDE.addEventListener("change", () => {
    if (sidebar.matches(":popover-open")) sidebar.hidePopover()
  })
}

function setInert(isInert: boolean): void {
  for (const element of document.querySelectorAll<HTMLElement>(AROUND)) {
    element.inert = isInert
  }
}
