import * as React from "react"

import { type ScrollPlace, scrollScale } from "@rawbyte/ui/lib/scroll-scale"

type Shown = {
  /** First row to draw. */
  first: number
  /** The row after the last one to draw. */
  end: number
  /** Subtract it from a place in the list to get the place in the scrolled element. */
  offset: number
  isAtTop: boolean
  /** Width of the scrolled window, or null before the first layout. */
  width: number | null
}

const START: ScrollPlace = { listTop: 0, scrollTop: 0, offset: 0 }

/** What a list needs to draw only the rows that can be seen. */
export type VirtualRows = Shown & {
  /** Height of the element that holds the rows. */
  height: number
  /** Returns the distance of a row from the top of that element. */
  topOf: (index: number) => number
  /** Scrolls just far enough to show a row, or puts it in the middle. */
  scrollTo: (index: number, align?: "nearest" | "center") => void
  /** Returns how many whole rows fit into the window. */
  pageRows: () => number
  onScroll: () => void
}

/**
 * Draws a long list of equally high rows by keeping only the visible ones in the page.
 *
 * @returns A ref for the element that scrolls, and what to draw in it.
 * @param options.count Number of rows, up to several million.
 * @param options.rowHeight Height of each row in CSS pixels.
 * @param options.headerHeight Height of a header that sticks to the top of the scrolled element.
 * @param options.overscan Extra rows above and below, so that fast scrolling shows no gap.
 */
export function useVirtualRows({
  count,
  rowHeight,
  headerHeight = 0,
  overscan = 12,
}: {
  count: number
  rowHeight: number
  headerHeight?: number
  overscan?: number
}): [ref: React.RefObject<HTMLDivElement | null>, rows: VirtualRows] {
  const ref = React.useRef<HTMLDivElement>(null)
  const place = React.useRef<ScrollPlace>(START)
  const lastRowHeight = React.useRef(rowHeight)
  const [shown, setShown] = React.useState<Shown>({
    first: 0,
    end: 0,
    offset: 0,
    isAtTop: true,
    width: null,
  })

  const roomOf = (element: HTMLElement) =>
    Math.max(0, element.clientHeight - headerHeight)

  const show = (next: ScrollPlace) => {
    const element = ref.current
    if (!element) return
    place.current = next
    if (Math.abs(element.scrollTop - next.scrollTop) >= 1) {
      element.scrollTop = next.scrollTop
      // The browser rounds, and the next event is compared with what it kept.
      place.current = { ...next, scrollTop: element.scrollTop }
    }
    const first = Math.max(0, Math.floor(next.listTop / rowHeight) - overscan)
    const end = Math.min(
      count,
      Math.ceil((next.listTop + roomOf(element)) / rowHeight) + overscan
    )
    const isAtTop = next.listTop < rowHeight / 2
    const width = element.clientWidth
    const { offset } = next
    setShown((old) =>
      old.first === first &&
      old.end === end &&
      old.offset === offset &&
      old.isAtTop === isAtTop &&
      old.width === width
        ? old
        : { first, end, offset, isAtTop, width }
    )
  }

  const measure = React.useEffectEvent((element: HTMLElement) => {
    const listTop = (place.current.listTop / lastRowHeight.current) * rowHeight
    lastRowHeight.current = rowHeight
    show(scrollScale(count * rowHeight, roomOf(element)).placeAt(listTop))
  })

  React.useLayoutEffect(() => {
    if (ref.current) measure(ref.current)
  }, [count, rowHeight, headerHeight])

  React.useLayoutEffect(() => {
    const element = ref.current
    if (!element) return
    const observer = new ResizeObserver(() => measure(element))
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  const rows: VirtualRows = {
    ...shown,
    height: scrollScale(count * rowHeight, 0).height,
    topOf: (index) => index * rowHeight - shown.offset,
    pageRows: () =>
      ref.current
        ? Math.max(1, Math.floor(roomOf(ref.current) / rowHeight) - 1)
        : 1,
    scrollTo: (index, align = "nearest") => {
      const element = ref.current
      if (!element) return
      const room = roomOf(element)
      const top = index * rowHeight
      const { listTop } = place.current
      const isVisible = top >= listTop && top + rowHeight <= listTop + room
      if (isVisible) return
      const target =
        align === "center"
          ? top - (room - rowHeight) / 2
          : top < listTop
            ? top
            : top + rowHeight - room
      show(scrollScale(count * rowHeight, room).placeAt(target))
    },
    onScroll: () => {
      const element = ref.current
      if (!element) return
      const scale = scrollScale(count * rowHeight, roomOf(element))
      show(scale.follow(element.scrollTop, place.current))
    },
  }
  return [ref, rows]
}
