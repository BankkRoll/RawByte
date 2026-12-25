import * as React from "react"

/** A step that is being dragged, and the place where it would land. */
export type Drag = { id: number; to: number }

/** Distance from the edge at which the list starts to scroll, in pixels. */
const EDGE = 32
const SCROLL_STEP = 12

/**
 * Lets the pointer move the items of a list.
 *
 * Items need `data-step`. Escape, or a drag that the system ends, leaves the order as it was.
 */
export function useReorder(onMove: (id: number, to: number) => void) {
  const listRef = React.useRef<HTMLOListElement>(null)
  const [drag, setDrag] = React.useState<Drag | null>(null)

  const placeAt = (id: number, y: number): number => {
    const items = [
      ...(listRef.current?.querySelectorAll<HTMLElement>("[data-step]") ?? []),
    ].filter((item) => item.dataset.step !== String(id))
    const after = items.findIndex((item) => {
      const { top, height } = item.getBoundingClientRect()
      return y < top + height / 2
    })
    return after < 0 ? items.length : after
  }

  const handleProps = (id: number, place: number) => ({
    onPointerDown: (event: React.PointerEvent<HTMLElement>) => {
      if (event.button !== 0) return
      event.currentTarget.setPointerCapture(event.pointerId)
      setDrag({ id, to: place })
    },
    onPointerMove: (event: React.PointerEvent<HTMLElement>) => {
      if (drag?.id !== id) return
      const scroller = listRef.current?.parentElement
      if (scroller) {
        const { top, bottom } = scroller.getBoundingClientRect()
        if (event.clientY < top + EDGE) scroller.scrollTop -= SCROLL_STEP
        if (event.clientY > bottom - EDGE) scroller.scrollTop += SCROLL_STEP
      }
      setDrag({ id, to: placeAt(id, event.clientY) })
    },
    onPointerUp: () => {
      if (drag?.id !== id) return
      setDrag(null)
      if (drag.to !== place) onMove(id, drag.to)
    },
    onPointerCancel: () => setDrag(null),
    onLostPointerCapture: () => setDrag(null),
  })

  return { listRef, drag, cancel: () => setDrag(null), handleProps }
}
