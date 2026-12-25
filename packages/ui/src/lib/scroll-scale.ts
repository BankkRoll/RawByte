/**
 * Scrolling through more rows than a browser can lay out.
 *
 * Browsers cut elements at about 17 to 33 million device pixels, which a million rows exceed. The
 * scrolled element is therefore never taller than a safe limit. The long list is divided into
 * stretches, and each stretch has an offset between its place in the list and its place in the
 * element. Within a stretch one pixel of scrolling is one pixel of the list, so the wheel and the
 * keyboard feel normal, and dragging the scrollbar still reaches every row.
 */

/** Tallest element, in CSS pixels, that every supported browser lays out at 300 percent scaling. */
export const MAX_SCROLL_HEIGHT = 5_000_000

const STRETCHES_PER_ELEMENT = 100
/** A longer way than this within one event is a dragged scrollbar, not a wheel. */
const LONGEST_STEP = 2_000

/** A place in the list, and how the element shows it. */
export type ScrollPlace = {
  /** Distance from the top of the list, in pixels. */
  listTop: number
  /** The matching `scrollTop` of the element. */
  scrollTop: number
  /** What to subtract from a place in the list to get its place in the element. */
  offset: number
}

/** Translates between a list and the element that scrolls it. */
export type ScrollScale = {
  /** Height of the scrolled element. */
  height: number
  /** Finds how to show a place in the list. */
  placeAt: (listTop: number) => ScrollPlace
  /** Finds the place in the list after the person scrolled. */
  follow: (scrollTop: number, before: ScrollPlace) => ScrollPlace
}

/**
 * Builds the translation for one size of list and window.
 *
 * @param listHeight Height of all rows together.
 * @param windowHeight Height of the visible part.
 * @param maxHeight The tallest element to use.
 */
export function scrollScale(
  listHeight: number,
  windowHeight: number,
  maxHeight = MAX_SCROLL_HEIGHT
): ScrollScale {
  const height = Math.min(listHeight, maxHeight)
  const stretch = height / STRETCHES_PER_ELEMENT
  const count = height < listHeight ? Math.floor(listHeight / stretch) : 1
  const offsetStep = count > 1 ? (listHeight - height) / (count - 1) : 0
  const lastTop = Math.max(0, listHeight - windowHeight)

  const offsetOf = (index: number) =>
    offsetStep * Math.min(count - 1, Math.max(0, index))

  const placeAt = (wanted: number): ScrollPlace => {
    const listTop = Math.min(lastTop, Math.max(0, wanted))
    const offset = count > 1 ? offsetOf(Math.floor(listTop / stretch)) : 0
    return { listTop, scrollTop: listTop - offset, offset }
  }

  return {
    height,
    placeAt,
    follow: (scrollTop, before) => {
      const isDragged = Math.abs(scrollTop - before.scrollTop) > LONGEST_STEP
      if (count === 1 || !isDragged) return placeAt(scrollTop + before.offset)
      const share = scrollTop / Math.max(1, height - windowHeight)
      const offset = offsetOf(Math.floor((share * lastTop) / stretch))
      return { listTop: scrollTop + offset, scrollTop, offset }
    },
  }
}
