import type { LayoutSpec, PaneSpec } from "./layouts"

const MIN_PANE_WIDTH = 224
const MIN_PANE_HEIGHT = 160
const DIVIDER = 1

/** The least room, in CSS pixels, in which every pane of a layout is still usable. */
export function smallestSize(spec: LayoutSpec): {
  width: number
  height: number
} {
  if (spec.kind === "pane") {
    return { width: MIN_PANE_WIDTH, height: MIN_PANE_HEIGHT }
  }
  const sizes = spec.children.map(({ content }) => smallestSize(content))
  const widths = sizes.map(({ width }) => width)
  const heights = sizes.map(({ height }) => height)
  const total = (values: number[]) =>
    values.reduce((sum, value) => sum + value, DIVIDER * (values.length - 1))
  return spec.direction === "row"
    ? { width: total(widths), height: Math.max(...heights) }
    : { width: Math.max(...widths), height: total(heights) }
}

/** Lists the panes of a layout in reading order. */
export function panesOfSpec(spec: LayoutSpec): PaneSpec[] {
  return spec.kind === "pane"
    ? [spec]
    : spec.children.flatMap(({ content }) => panesOfSpec(content))
}
