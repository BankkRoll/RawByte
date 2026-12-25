/** Marks the heading being read in the contents, and closes them after a choice. */
export function startContents(): void {
  const contents = document.querySelector<HTMLElement>(".contents")
  if (!contents) return
  const links = new Map(
    [...contents.querySelectorAll("a")].map((link) => [
      decodeURIComponent(link.hash.slice(1)),
      link,
    ])
  )
  const headings = [...links.keys()].flatMap(
    (id) => document.getElementById(id) ?? []
  )
  let marked: HTMLAnchorElement | undefined

  const update = () => {
    const line = innerHeight / 3
    const isAtEnd =
      scrollY > 0 &&
      innerHeight + scrollY >= document.documentElement.scrollHeight - 2
    const passed = headings.filter(
      (heading) =>
        heading.checkVisibility() && heading.getBoundingClientRect().top < line
    )
    const id = (isAtEnd ? headings.at(-1) : passed.at(-1))?.id ?? ""
    const link = links.get(id)
    if (link === marked) return
    marked?.removeAttribute("aria-current")
    link?.setAttribute("aria-current", "true")
    marked = link
    // Only the list moves. `scrollIntoView` would move the page too.
    if (link && contents.scrollHeight > contents.clientHeight) {
      contents.scrollTop = link.offsetTop - contents.clientHeight / 2
    }
  }
  addEventListener("scroll", update, { passive: true })
  addEventListener("resize", update, { passive: true })
  update()

  contents.addEventListener("click", (event) => {
    const isLink = event.target instanceof Element && event.target.closest("a")
    if (isLink && contents.matches(":popover-open")) contents.hidePopover()
  })
}
