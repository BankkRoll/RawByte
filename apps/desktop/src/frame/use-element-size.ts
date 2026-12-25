import * as React from "react"

/** The size of an element in CSS pixels. */
export type ElementSize = { width: number; height: number }

/**
 * Follows the size of an element, so that a pane can adapt to its own room instead of the window.
 *
 * @returns A ref for the element, and its size. The size is null until the first layout, which
 *   happens before anything is painted.
 */
export function useElementSize<T extends HTMLElement>(): [
  React.RefObject<T | null>,
  ElementSize | null,
] {
  const ref = React.useRef<T>(null)
  const [size, setSize] = React.useState<ElementSize | null>(null)

  React.useLayoutEffect(() => {
    const element = ref.current
    if (!element) return
    const observer = new ResizeObserver(() => {
      const { clientWidth: width, clientHeight: height } = element
      setSize((old) =>
        old?.width === width && old.height === height ? old : { width, height }
      )
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  return [ref, size]
}
