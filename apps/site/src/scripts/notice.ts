/**
 * Tells the styles how much of the notice is still in the window. The lists beside a page and the
 * panel below the bar then end where the window does, also before the notice has scrolled away.
 */
export function startNotice(): void {
  const notice = document.querySelector(".notice")
  if (!notice) return
  let shown = 0
  const update = () => {
    const visible = Math.max(0, notice.getBoundingClientRect().bottom)
    if (visible === shown) return
    shown = visible
    document.documentElement.style.setProperty(
      "--notice-visible",
      `${visible}px`
    )
  }
  addEventListener("scroll", update, { passive: true })
  new ResizeObserver(update).observe(notice)
  update()
}
