import { Box, Drawing, Line } from "./drawing.tsx"

const WIDE = 660
const NARROW = 300
const GAP = 28

/** One box of a chain. */
export interface Step {
  name: string
  lines: readonly string[]
  tone?: "main" | "good"
}

/** Steps that follow each other, from left to right. */
export function Row({ steps }: { steps: readonly Step[] }) {
  const width = (WIDE - GAP * (steps.length - 1)) / steps.length
  const height = heightOf(Math.max(...steps.map(({ lines }) => lines.length)))
  const middle = Math.round(height / 2) + 0.5
  return (
    <Drawing size="wide" width={WIDE} height={height}>
      {steps.map((step, index) => {
        const x = Math.round(index * (width + GAP))
        return (
          <g key={index}>
            {index > 0 && (
              <Line
                points={`${x - GAP},${middle} ${x},${middle}`}
                head="right"
              />
            )}
            <Box
              x={x}
              y={0}
              width={Math.floor(width)}
              height={height}
              {...step}
            />
          </g>
        )
      })}
    </Drawing>
  )
}

/** Steps that follow each other, from top to bottom. */
export function Column({ steps }: { steps: readonly Step[] }) {
  const tops: number[] = []
  let bottom = 0
  for (const { lines } of steps) {
    tops.push(bottom)
    bottom += heightOf(lines.length) + GAP
  }
  return (
    <Drawing size="narrow" width={NARROW} height={bottom - GAP}>
      {steps.map((step, index) => {
        const y = tops[index] ?? 0
        return (
          <g key={index}>
            {index > 0 && (
              <Line points={`150.5,${y - GAP} 150.5,${y}`} head="down" />
            )}
            <Box
              x={0}
              y={y}
              width={NARROW}
              height={heightOf(step.lines.length)}
              {...step}
            />
          </g>
        )
      })}
    </Drawing>
  )
}

function heightOf(lines: number): number {
  return 40 + lines * 18
}
