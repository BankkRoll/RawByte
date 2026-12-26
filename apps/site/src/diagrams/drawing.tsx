/** The few shapes that every drawing is made of. Units are CSS pixels, so text is never scaled. */

import type { ReactNode } from "react"

const LINE = 18

/** A drawing for wide and narrow pages, with the same content in words. */
export interface Diagram {
  text: string
  drawing: ReactNode
}

/** A drawing for one width of the page. */
export function Drawing(props: {
  width: number
  height: number
  /** Which width of the page shows it. */
  size: "wide" | "narrow"
  children: ReactNode
}) {
  const { width, height, size, children } = props
  return (
    <svg
      className={`drawing is-${size}`}
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  )
}

/** A box with a name and lines of text below it. */
export function Box(props: {
  x: number
  y: number
  width: number
  height: number
  name: string
  lines?: readonly string[]
  tone?: "main" | "good" | "bad" | "quiet"
}) {
  const { x, y, width, height, name, lines = [], tone } = props
  const top = y + height / 2 - (lines.length * LINE) / 2 + 4.5
  return (
    <g className="box" data-tone={tone}>
      <rect x={x + 0.5} y={y + 0.5} width={width - 1} height={height - 1} />
      <text className="box-name" x={x + 12} y={top}>
        {name}
      </text>
      {lines.map((line, index) => (
        <text key={line} x={x + 12} y={top + (index + 1) * LINE}>
          {line}
        </text>
      ))}
    </g>
  )
}

/**
 * A line of straight parts that ends in an arrow.
 *
 * @param props.points Corners as `x,y`, separated by spaces.
 * @param props.head Direction of the arrow, or nothing for a plain line.
 */
export function Line(props: {
  points: string
  head?: "right" | "down"
  isDotted?: boolean
}) {
  const [x = 0, y = 0] =
    props.points.split(" ").at(-1)?.split(",").map(Number) ?? []
  return (
    <g className="line" data-dotted={props.isDotted}>
      <polyline points={props.points} />
      {props.head === "right" && (
        <path d={`M${x - 7} ${y - 4} L${x} ${y} L${x - 7} ${y + 4} Z`} />
      )}
      {props.head === "down" && (
        <path d={`M${x - 4} ${y - 7} L${x} ${y} L${x + 4} ${y - 7} Z`} />
      )}
    </g>
  )
}
