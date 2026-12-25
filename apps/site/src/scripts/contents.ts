/** Marks the heading being read in the list beside the page. */
export function startContents(): void {
  const links = new Map(
    [...document.querySelectorAll<HTMLAnchorElement>(".contents a")].map(
      (link) => [decodeURIComponent(link.hash.slice(1)), link]
    )
  )
  const headings = [...links.keys()].flatMap(
    (id) => document.getElementById(id) ?? []
  )
  if (headings.length === 0) return

  const update = () => {
    const line = innerHeight / 3
    const passed = headings.filter(
      (heading) => heading.getBoundingClientRect().top < line
    )
    const current = passed.at(-1)?.id
    for (const [id, link] of links) {
      if (id === current) link.setAttribute("aria-current", "true")
      else link.removeAttribute("aria-current")
    }
  }
  new IntersectionObserver(update, {
    rootMargin: "0px 0px -66% 0px",
  }).observe(document.body)
  addEventListener("scroll", update, { passive: true })
  update()
}

/** Scrolls the list of pages so that the open page can be seen in it. */
export function showCurrentPage(): void {
  const sidebar = document.querySelector(".docs > .sidebar")
  const link = sidebar?.querySelector("[aria-current]")
  if (!sidebar || !link) return
  const box = sidebar.getBoundingClientRect()
  const { top, bottom } = link.getBoundingClientRect()
  if (bottom > box.bottom) sidebar.scrollTop += top - box.top - box.height / 2
}
