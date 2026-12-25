import * as React from "react"

type Shown = {
  /** First item to draw. */
  first: number
  /** The item after the last one to draw. */
  end: number
  /** Height of everything above and below the drawn items. */
  above: number
  below: number
  isAtEnd: boolean
}

/** Moves a conversation from outside. */
export type ThreadHandle = {
  scrollToEnd: () => void
  /** Puts an item at the top. Nothing happens when it does not exist. */
  scrollTo: (key: string) => void
}

const NOTHING: Shown = { first: 0, end: 0, above: 0, below: 0, isAtEnd: true }

/** Drawn above and below the window, in pixels, so that fast scrolling shows no gap. */
const OVERSCAN = 800
/** Closer to the end than this counts as being there. */
const END_ZONE = 32

/**
 * Draws a long conversation by keeping only the messages near the window in the page.
 *
 * Messages have any height and grow while they are written. Three things keep the text in place:
 * every drawn item is measured, a change above the window moves the scroll position by the same
 * amount before the next paint, and the end is followed only while the reader is there.
 *
 * Each step costs time in proportion to the number of items, about 0.05 ms for 5,000.
 *
 * @param keys One stable name per item, in order.
 * @param estimate Height of an item that was never drawn.
 */
export function useThread(keys: readonly string[], estimate: number) {
  const scroller = React.useRef<HTMLDivElement>(null)
  const heights = React.useRef(new Map<string, number>())
  const nodes = React.useRef(new Map<Element, string>())
  const latest = React.useRef(keys)
  const follows = React.useRef(true)
  const lastTop = React.useRef(0)
  const target = React.useRef<string | null>(null)
  const observer = React.useRef<ResizeObserver | null>(null)
  const [shown, setShown] = React.useState<Shown>(NOTHING)

  const heightOf = React.useCallback(
    (key: string) => heights.current.get(key) ?? estimate,
    [estimate]
  )

  const draw = React.useCallback(() => {
    const element = scroller.current
    if (!element) return
    const top = element.scrollTop - OVERSCAN
    const bottom = element.scrollTop + element.clientHeight + OVERSCAN
    let place = 0
    let first = -1
    let end = 0
    let above = 0
    let below = 0
    latest.current.forEach((key, index) => {
      const height = heightOf(key)
      if (place + height < top) above += height
      else if (place > bottom) below += height
      else {
        if (first < 0) first = index
        end = index + 1
      }
      place += height
    })
    const next = {
      first: Math.max(first, 0),
      end,
      above,
      below,
      isAtEnd: follows.current,
    }
    setShown((old) =>
      old.first === next.first &&
      old.end === next.end &&
      old.above === next.above &&
      old.below === next.below &&
      old.isAtEnd === next.isAtEnd
        ? old
        : next
    )
  }, [heightOf])

  const settle = React.useCallback(() => {
    const element = scroller.current
    if (!element) return
    if (follows.current) element.scrollTop = element.scrollHeight
    else if (target.current !== null) {
      let place = 0
      for (const key of latest.current) {
        if (key === target.current) break
        place += heightOf(key)
      }
      element.scrollTop = place
    }
    lastTop.current = element.scrollTop
  }, [heightOf])

  React.useLayoutEffect(() => {
    const element = scroller.current
    if (!element) return
    const observed = new ResizeObserver((entries) => {
      let shift = 0
      const edge = element.getBoundingClientRect().top
      for (const entry of entries) {
        const key = nodes.current.get(entry.target)
        if (key === undefined || !entry.target.isConnected) continue
        const height = entry.borderBoxSize[0]?.blockSize ?? 0
        const difference = height - heightOf(key)
        if (difference === 0) continue
        // The box already has its new height, so its old end tells whether it was above.
        const box = entry.target.getBoundingClientRect()
        if (box.bottom - difference <= edge) shift += difference
        heights.current.set(key, height)
      }
      if (shift !== 0 && !follows.current && target.current === null) {
        element.scrollTop += shift
      }
      settle()
      draw()
    })
    observer.current = observed
    observed.observe(element)
    for (const node of nodes.current.keys()) observed.observe(node)
    return () => {
      observed.disconnect()
      observer.current = null
    }
  }, [draw, heightOf, settle])

  React.useLayoutEffect(() => {
    latest.current = keys
    draw()
  }, [keys, draw])

  // The padding belongs to the drawn items, so both must be in place before the position is set.
  React.useLayoutEffect(settle, [shown, settle])

  const onScroll = () => {
    const element = scroller.current
    if (!element) return
    const top = element.scrollTop
    const rest = element.scrollHeight - element.clientHeight - top
    if (rest <= END_ZONE) follows.current = true
    else if (top < lastTop.current - 1) follows.current = false
    lastTop.current = top
    draw()
  }

  /** The reader takes over, so nothing may pull the text back any more. */
  const onTakeOver = () => {
    target.current = null
  }

  const itemRef = React.useCallback((key: string) => {
    return (node: HTMLElement | null) => {
      if (!node) return undefined
      nodes.current.set(node, key)
      observer.current?.observe(node)
      return () => {
        observer.current?.unobserve(node)
        nodes.current.delete(node)
        // Keyboard users would otherwise start again at the top of the window.
        if (node.contains(document.activeElement)) {
          scroller.current?.focus({ preventScroll: true })
        }
      }
    }
  }, [])

  const handle = React.useMemo<ThreadHandle>(
    () => ({
      scrollToEnd: () => {
        target.current = null
        follows.current = true
        settle()
        draw()
      },
      scrollTo: (key) => {
        if (!latest.current.includes(key)) return
        follows.current = false
        target.current = key
        settle()
        draw()
      },
    }),
    [draw, settle]
  )

  return { scroller, shown, onScroll, onTakeOver, itemRef, handle }
}
