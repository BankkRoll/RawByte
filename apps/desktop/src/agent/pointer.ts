/** The last known position of the mouse, or null when there is none, as on a touch screen. */
let last: { x: number; y: number } | null = null

const remember = (event: PointerEvent) => {
  last =
    event.pointerType === "mouse"
      ? { x: event.clientX, y: event.clientY }
      : null
}
window.addEventListener("pointermove", remember, { passive: true })
window.addEventListener("pointerdown", remember, { passive: true })
document.documentElement.addEventListener("pointerleave", () => {
  last = null
})

/** Returns how far down in an element the pointer is, from 0 to 1, or null when it is elsewhere. */
export function pointerIn(element: Element): number | null {
  if (last === null) return null
  const { left, right, top, bottom, height } = element.getBoundingClientRect()
  const { x, y } = last
  return x < left || x > right || y < top || y > bottom || height === 0
    ? null
    : (y - top) / height
}
