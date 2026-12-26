// Runs right after the sidebar is read and before it is painted. It opens what the reader opened on
// the page before, and shows the link of this page.
;(() => {
  const sidebar = document.currentScript?.parentElement
  if (!sidebar) return
  // The list ends higher while the notice is visible, which decides how far it has to scroll.
  // `notice.ts` keeps the value up to date.
  const notice = document.querySelector(".notice")
  document.documentElement.style.setProperty(
    "--notice-visible",
    `${Math.max(0, notice?.getBoundingClientRect().bottom ?? 0)}px`
  )
  let top = 0
  try {
    const [scrolled, ...open] = (
      sessionStorage.getItem("sidebar") ?? "0"
    ).split("|")
    top = Number(scrolled) || 0
    for (const fold of sidebar.querySelectorAll("details")) {
      if (open.includes(fold.dataset.fold ?? "")) fold.open = true
    }
  } catch {
    // Storage can be blocked. The section of this page is open anyway.
  }
  sidebar.scrollTop = top
  const link = sidebar.querySelector("[aria-current]")
  if (!link) return
  const box = sidebar.getBoundingClientRect()
  const { top: start, bottom: end } = link.getBoundingClientRect()
  if (start < box.top + 32 || end > box.bottom - 32) {
    sidebar.scrollTop += start - box.top - box.height / 2
  }
})()
